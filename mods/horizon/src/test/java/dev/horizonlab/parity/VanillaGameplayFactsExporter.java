package dev.horizonlab.parity;

import com.google.gson.*;
import com.mojang.serialization.JsonOps;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.level.block.sounds.BlockSoundSet;
import java.util.List;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.phys.shapes.BooleanOp;
import net.minecraft.world.phys.shapes.Shapes;

/**
 * Original exporter of per-state gameplay facts read through vanilla's own accessors:
 * light, hardness, sounds and tool requirements. Item components come from the
 * vanilla data generator's component reports.
 */
public final class VanillaGameplayFactsExporter {
    static RegistryAccess loadWorld() {
        var repo = ServerPacksSource.createVanillaTrustedRepository();
        repo.reload();
        repo.setSelected(List.of("vanilla"));
        try (var resources = new MultiPackResourceManager(PackType.SERVER_DATA, repo.openAllSelected())) {
            var layers = RegistryLayer.createRegistryAccess();
            var tags = TagLoader.loadTagsForExistingRegistries(resources, layers.getLayer(RegistryLayer.STATIC));
            var context = TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLD), tags);
            return RegistryDataLoader.load(resources, context, RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
        }
    }

    private static JsonObject sound(java.util.Optional<net.minecraft.core.Holder<net.minecraft.sounds.SoundEvent>> holder) {
        if (holder.isEmpty()) return null;
        var event = holder.get().value();
        var result = new JsonObject();
        result.addProperty("id", event.location().toString());
        return result;
    }

    /** Writes each state as it is read: the whole file (56 MB) never sits in memory. */
    private static void states(Gson gson, com.google.gson.stream.JsonWriter out) throws java.io.IOException {
        var level = EmptyBlockGetter.INSTANCE;
        var sets = loadWorld().lookupOrThrow(Registries.BLOCK_SOUND_SET);
        for (var state : Block.BLOCK_STATE_REGISTRY) {
            var o = new JsonObject();
            var block = state.getBlock();
            o.addProperty("id", Block.getId(state));
            o.addProperty("emission", state.getLightEmission());
            o.addProperty("dampening", state.getLightDampening());
            o.addProperty("skylight_down", state.propagatesSkylightDown());
            o.addProperty("shape_occlusion", state.useShapeForLightOcclusion());
            o.addProperty("can_occlude", state.canOcclude());
            o.addProperty("solid_render", state.isSolidRender());
            o.addProperty("hardness", state.getDestroySpeed(level, BlockPos.ZERO));
            o.addProperty("requires_tool", state.requiresCorrectToolForDrops());
            o.addProperty("replaceable", state.canBeReplaced());
            o.addProperty("random_ticks", state.isRandomlyTicking());
            o.addProperty("block_entity", state.hasBlockEntity());
            o.addProperty("render_shape", state.getRenderShape().name());
            o.addProperty("liquid", state.liquid());
            o.addProperty("ignited_by_lava", state.ignitedByLava());
            o.addProperty("push", state.getPistonPushReaction().name());
            o.addProperty("offset", state.hasOffsetFunction());
            o.addProperty("full_collision", state.isCollisionShapeFullBlock(level, BlockPos.ZERO));
            o.addProperty("map_color", state.getMapColor(level, BlockPos.ZERO).col);
            // The outline (selection) shape without the random offset, as boxes
            // for picking and as the edges LevelRenderer draws.
            var offset = state.getOffset(BlockPos.ZERO);
            var shape = state.getShape(level, BlockPos.ZERO);
            // Some offset models (e.g. tall flowers) have an unshifted outline.
            boolean outlineOffset = state.hasOffsetFunction() && Shapes.joinIsNotEmpty(
                shape, state.getShape(level, new BlockPos(17, 0, 29)), BooleanOp.NOT_SAME);
            o.addProperty("outline_offset", outlineOffset);
            if (outlineOffset) shape = shape.move(-offset.x, -offset.y, -offset.z);
            var boxes = new JsonArray();
            for (var box : shape.toAabbs()) {
                var b = new JsonArray();
                for (double v : new double[] {box.minX, box.minY, box.minZ, box.maxX, box.maxY, box.maxZ}) b.add(v);
                boxes.add(b);
            }
            o.add("outline", boxes);
            var edges = new JsonArray();
            shape.forAllEdges((x0, y0, z0, x1, y1, z1) -> {
                var e = new JsonArray();
                for (double v : new double[] {x0, y0, z0, x1, y1, z1}) e.add(v);
                edges.add(e);
            });
            o.add("outline_edges", edges);
            o.addProperty("friction", block.getFriction());
            o.addProperty("speed_factor", block.getSpeedFactor());
            o.addProperty("jump_factor", block.getJumpFactor());
            o.addProperty("explosion_resistance", block.getExplosionResistance());
            o.addProperty("item", BuiltInRegistries.ITEM.getKey(block.asItem()).toString());
            var sound = state.getSounds().map(key -> sets.getOrThrow(key).value()).orElse(BlockSoundSet.EMPTY);
            var sounds = new JsonObject();
            sounds.addProperty("volume", sound.volume());
            sounds.addProperty("pitch", sound.pitch());
            sounds.add("break", sound(sound.breakSound()));
            sounds.add("step", sound(sound.stepSound()));
            sounds.add("place", sound(sound.placeSound()));
            sounds.add("hit", sound(sound.hitSound()));
            sounds.add("fall", sound(sound.fallSound()));
            o.add("sound", sounds);
            gson.toJson(o, out);
        }
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        // The same bytes Gson.toJson(JsonElement) gives for {"states": [...]}.
        var gson = new Gson();
        // Streamed beside the target and moved over it when whole: a run stopped halfway leaves
        // no short file for the next preparation to keep.
        var target = Path.of(args[0]);
        var partial = target.resolveSibling(target.getFileName() + ".partial");
        try (var out = gson.newJsonWriter(Files.newBufferedWriter(partial, StandardCharsets.UTF_8))) {
            out.beginObject().name("states").beginArray();
            states(gson, out);
            out.endArray().endObject();
        }
        Files.move(partial, target, StandardCopyOption.REPLACE_EXISTING);
    }
}
