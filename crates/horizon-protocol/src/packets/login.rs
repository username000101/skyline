//! Login state: offline/online hello, encryption request, compression,
//! login plugin queries and the finished game profile.
use crate::{
    buf::{Bool, Bytes, Ident, Opt, RestN, Str, StrN, Uuid, VarInt},
    packet, packet_enum,
    packets::Empty,
};

packet!(
    /// com.mojang.authlib.properties.Property.
    Property {
        name: String => StrN<64>,
        value: String => Str,
        signature: Option<String> => Opt<StrN<1024>>,
    }
);
packet!(
    /// ByteBufCodecs.GAME_PROFILE.
    GameProfile {
        uuid: u128 => Uuid,
        name: String => StrN<16>,
        // ByteBufCodecs.GAME_PROFILE_PROPERTIES: at most 16.
        properties: Vec<Property> => crate::buf::ListN<Property, 16>,
    }
);
packet!(Disconnect { reason_json: String => StrN<262144> });
packet!(Hello {
    server_id: String => StrN<20>,
    public_key: Vec<u8> => Bytes,
    challenge: Vec<u8> => Bytes,
    should_authenticate: bool => Bool,
});
packet!(LoginFinished { profile: GameProfile => GameProfile, session: u128 => Uuid });
packet!(Compression { threshold: i32 => VarInt });
/// `ClientboundCustomQueryPacket.MAX_PAYLOAD_SIZE` and `ServerboundCustomQueryAnswerPacket.MAX_PAYLOAD_SIZE`.
pub const MAX_QUERY_PAYLOAD: usize = 1_048_576;
packet!(CustomQuery {
    transaction: i32 => VarInt,
    channel: String => Ident,
    data: Vec<u8> => RestN<MAX_QUERY_PAYLOAD>,
});
packet!(CookieRequest { key: String => Ident });

packet_enum!(Clientbound, crate::ids::login::clientbound {
    Disconnect(Disconnect) = LOGIN_DISCONNECT,
    Hello(Hello) = KEY,
    LoginFinished(LoginFinished) = LOGIN_FINISHED,
    Compression(Compression) = SETUP_COMPRESSION,
    CustomQuery(CustomQuery) = CUSTOM_QUERY,
    CookieRequest(CookieRequest) = COOKIE_REQUEST,
});

packet!(ServerHello { name: String => StrN<16>, uuid: u128 => Uuid });
packet!(Key { key: Vec<u8> => Bytes, challenge: Vec<u8> => Bytes });
packet!(CustomQueryAnswer {
    transaction: i32 => VarInt,
    payload: Option<Vec<u8>> => Opt<RestN<MAX_QUERY_PAYLOAD>>,
});
packet!(CookieResponse { key: String => Ident, payload: Option<Vec<u8>> => Opt<crate::buf::BytesN<{ super::configuration::MAX_COOKIE }>> });

packet_enum!(Serverbound, crate::ids::login::serverbound {
    Hello(ServerHello) = HELLO,
    Key(Key) = KEY,
    CustomQueryAnswer(CustomQueryAnswer) = CUSTOM_QUERY_ANSWER,
    LoginAcknowledged(Empty) = LOGIN_ACKNOWLEDGED,
    CookieResponse(CookieResponse) = COOKIE_RESPONSE,
});

/// Client-side option negotiation. The 779 acknowledgment still uses the
/// previous framing. Earlier adapters and in-process servers use the local codec.
#[derive(Default)]
pub struct ClientOptions {
    pending: Option<i32>,
}

impl ClientOptions {
    /// Receives through changes of framing. The caller acknowledges a local
    /// LoginFinished. The external form must be acknowledged before switching.
    pub fn receive(&mut self, c: &mut crate::connection::Connection) -> crate::Result<Clientbound> {
        use crate::ids::login::{clientbound as cb, serverbound as sb};
        let native =
            !c.is_memory() && c.writer.server_version() == crate::adapter::ServerVersion::Current;
        loop {
            let (id, payload) = c.recv()?;
            if !native {
                return Clientbound::decode(id, &payload);
            }
            match id {
                cb::SETUP_COMPRESSION => {
                    let Clientbound::Compression(p) = Clientbound::decode(id, &payload)? else {
                        unreachable!()
                    };
                    self.pending = Some(p.threshold);
                }
                cb::APPLY_OPTIONS => {
                    let [flags] = payload.as_slice() else {
                        return Err(crate::Error::new("invalid connection options"));
                    };
                    self.apply(c, *flags, sb::OPTIONS_APPLIED)?;
                }
                cb::LOGIN_FINISHED => {
                    if let Ok(packet) = Clientbound::decode(id, &payload) {
                        return Ok(packet);
                    }
                    let (&flags, body) = payload
                        .split_last()
                        .ok_or_else(|| crate::Error::new("missing login options"))?;
                    let packet = Clientbound::decode(id, body)?;
                    self.apply(c, flags, sb::LOGIN_ACKNOWLEDGED)?;
                    c.reader.protocol_779 = true;
                    return Ok(packet);
                }
                // A Horizon LAN host can send the local LoginFinished already
                // framed for compression. Only accept that exact packet.
                0 | 7.. if self.pending.is_some() => {
                    if id == 0
                        && let Ok(packet) = Clientbound::decode(id, &payload)
                    {
                        return Ok(packet);
                    }
                    let threshold = self.pending.take().unwrap();
                    let mut frame = crate::buf::Writer::new();
                    frame.varint(id);
                    frame.bytes(&payload);
                    let body = match crate::frame::body(
                        &frame.data,
                        usize::try_from(threshold).ok(),
                        &mut crate::frame::Inflater::default(),
                    )? {
                        crate::frame::Body::Plain(at) => frame.data[at..].to_vec(),
                        crate::frame::Body::Inflated(data) => data,
                    };
                    let mut r = crate::buf::Reader::new(&body);
                    if r.varint()? != cb::LOGIN_FINISHED {
                        return Err(crate::Error::new("unexpected compressed login packet"));
                    }
                    let packet = Clientbound::decode(cb::LOGIN_FINISHED, r.rest())?;
                    c.set_compression(threshold);
                    return Ok(packet);
                }
                _ => return Clientbound::decode(id, &payload),
            }
        }
    }

    fn apply(
        &mut self,
        c: &mut crate::connection::Connection,
        flags: u8,
        ack: i32,
    ) -> crate::Result<()> {
        if flags & !2 != 0 {
            return Err(crate::Error::new("unsupported login options"));
        }
        let threshold = if flags & 2 != 0 {
            Some(
                self.pending
                    .take()
                    .ok_or_else(|| crate::Error::new("missing compression threshold"))?,
            )
        } else {
            None
        };
        let mut w = crate::buf::Writer::new();
        w.varint(ack);
        c.send(&w.data)?;
        if let Some(t) = threshold {
            c.set_compression(t);
        }
        Ok(())
    }
}

#[cfg(test)]
mod option_tests {
    use super::*;
    use crate::connection::Connection;
    use std::net::{TcpListener, TcpStream};
    use std::time::Duration;

    #[test]
    fn acknowledge_before_switching_compression() {
        for separate in [false, true] {
            let socket = TcpListener::bind("127.0.0.1:0").unwrap();
            let stream = TcpStream::connect(socket.local_addr().unwrap()).unwrap();
            let peer = socket.accept().unwrap().0;
            for side in [&stream, &peer] {
                side.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            }
            let mut client = Connection::from_stream(stream).unwrap();
            let mut server = Connection::from_stream(peer).unwrap();
            server.send(&[3, 1]).unwrap();
            if separate {
                server.send(&[6, 2]).unwrap();
                server.set_compression(1);
            }
            let mut finish = vec![2];
            finish.extend([0; 16]);
            finish.extend([1, b'A', 0]);
            finish.extend([0; 16]);
            finish.push(if separate { 0 } else { 2 });
            server.send(&finish).unwrap();
            let mut options = ClientOptions::default();
            assert!(matches!(
                options.receive(&mut client).unwrap(),
                Clientbound::LoginFinished(_)
            ));
            if separate {
                server.reader.threshold = None;
                assert_eq!(server.recv().unwrap(), (5, vec![]));
                server.set_compression(1);
            }
            assert_eq!(server.recv().unwrap(), (3, vec![]));
            server.set_compression(1);
            client.send(&[7, 42]).unwrap();
            assert_eq!(server.recv().unwrap(), (7, vec![42]));
        }
    }
}

// Generated retained-allocation traversals; regenerate with protocol-retained-gen.

// End generated retained traversals.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cookies_and_profile_properties_keep_vanillas_caps() {
        use crate::buf::{Reader, Writer};
        let response = |n: usize| {
            let mut w = Writer::new();
            w.string("a:b");
            w.bool(true);
            w.byte_array(&vec![7; n]);
            w.data
        };
        let read = |data: &[u8]| {
            <CookieResponse as crate::buf::Codec<CookieResponse>>::read(&mut Reader::new(data))
        };
        assert!(read(&response(5120)).is_ok());
        assert!(read(&response(5121)).is_err());
        let profile = |n: usize| GameProfile {
            uuid: 1,
            name: "Kim".into(),
            properties: (0..n)
                .map(|i| Property {
                    name: format!("p{i}"),
                    value: String::new(),
                    signature: None,
                })
                .collect(),
        };
        let bytes = |p: &GameProfile| {
            let mut w = Writer::new();
            <GameProfile as crate::buf::Codec<GameProfile>>::write(p, &mut w);
            w.data
        };
        let read = |data: &[u8]| {
            <GameProfile as crate::buf::Codec<GameProfile>>::read(&mut Reader::new(data))
        };
        assert!(read(&bytes(&profile(16))).is_ok());
        assert!(read(&bytes(&profile(17))).is_err());
    }
    use crate::packets::round_trip;

    #[test]
    fn login_round_trips() {
        let profile = GameProfile {
            uuid: crate::crypto::offline_uuid("Horizon"),
            name: "Horizon".into(),
            properties: vec![Property {
                name: "textures".into(),
                value: "e30=".into(),
                signature: None,
            }],
        };
        for p in [
            Clientbound::Disconnect(Disconnect {
                reason_json: "{\"text\":\"bye\"}".into(),
            }),
            Clientbound::Hello(Hello {
                server_id: String::new(),
                public_key: vec![1, 2],
                challenge: vec![3; 4],
                should_authenticate: true,
            }),
            Clientbound::LoginFinished(LoginFinished {
                profile,
                session: 7,
            }),
            Clientbound::Compression(Compression { threshold: 256 }),
            Clientbound::CustomQuery(CustomQuery {
                transaction: 3,
                channel: "velocity:player_info".into(),
                data: vec![1],
            }),
            Clientbound::CookieRequest(CookieRequest { key: "a:b".into() }),
        ] {
            round_trip(p, Clientbound::encode, Clientbound::decode);
        }
        for p in [
            Serverbound::Hello(ServerHello {
                name: "Horizon".into(),
                uuid: 1,
            }),
            Serverbound::Key(Key {
                key: vec![9; 128],
                challenge: vec![8; 128],
            }),
            Serverbound::CustomQueryAnswer(CustomQueryAnswer {
                transaction: 3,
                payload: None,
            }),
            Serverbound::LoginAcknowledged(Empty),
            Serverbound::CookieResponse(CookieResponse {
                key: "a:b".into(),
                payload: Some(vec![1]),
            }),
        ] {
            round_trip(p, Serverbound::encode, Serverbound::decode);
        }
    }

    #[test]
    fn rejects_trailing_bytes_and_long_names() {
        let mut body = Serverbound::LoginAcknowledged(Empty).encode();
        body.push(0);
        assert!(Serverbound::decode(3, &body[1..]).is_err());
        let long = Serverbound::Hello(ServerHello {
            name: "x".repeat(17),
            uuid: 0,
        })
        .encode();
        assert!(Serverbound::decode(0, &long[1..]).is_err());
    }

    /// `ClientboundCustomQueryPacket` and `ServerboundCustomQueryAnswerPacket` read what is left
    /// of the packet after their fixed fields as the payload, and refuse more than 1048576 bytes
    /// ("Payload may not be larger than 1048576 bytes"); exactly that many is read.
    #[test]
    fn a_login_query_payload_is_at_most_a_mebibyte() {
        const MAX: usize = 1_048_576;
        let query = |n: usize| {
            Clientbound::CustomQuery(CustomQuery {
                transaction: 3,
                channel: "velocity:player_info".into(),
                data: vec![7; n],
            })
            .encode()
        };
        let answer = |n: usize| {
            Serverbound::CustomQueryAnswer(CustomQueryAnswer {
                transaction: 3,
                payload: Some(vec![7; n]),
            })
            .encode()
        };
        let query_id = crate::ids::login::clientbound::CUSTOM_QUERY;
        let answer_id = crate::ids::login::serverbound::CUSTOM_QUERY_ANSWER;
        for n in [0, 1, MAX] {
            match Clientbound::decode(query_id, &query(n)[1..]).unwrap() {
                Clientbound::CustomQuery(q) => assert_eq!(q.data.len(), n),
                other => panic!("{other:?}"),
            }
            match Serverbound::decode(answer_id, &answer(n)[1..]).unwrap() {
                Serverbound::CustomQueryAnswer(a) => {
                    assert_eq!(a.payload.map(|p| p.len()), Some(n));
                }
                other => panic!("{other:?}"),
            }
        }
        // (Not `unwrap_err`: it would print the whole payload if one were read.)
        let Err(too_big) = Clientbound::decode(query_id, &query(MAX + 1)[1..]) else {
            panic!("a query payload one byte over the cap was read");
        };
        assert!(too_big.0.contains("1048576"), "{too_big:?}");
        let Err(too_big) = Serverbound::decode(answer_id, &answer(MAX + 1)[1..]) else {
            panic!("an answer payload one byte over the cap was read");
        };
        assert!(too_big.0.contains("1048576"), "{too_big:?}");
        // An answer with no payload is still read.
        let none = Serverbound::CustomQueryAnswer(CustomQueryAnswer {
            transaction: 3,
            payload: None,
        })
        .encode();
        assert!(Serverbound::decode(answer_id, &none[1..]).is_ok());
    }
}
