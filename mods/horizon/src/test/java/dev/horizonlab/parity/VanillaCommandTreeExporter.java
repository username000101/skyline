package dev.horizonlab.parity;

import com.mojang.brigadier.CommandDispatcher;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.commands.ArgumentUtils;
import net.minecraft.commands.CommandBuildContext;
import net.minecraft.commands.CommandSourceStack;
import net.minecraft.commands.Commands;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.flag.FeatureFlags;

/** Export registration order independently of live parsing and suggestion contexts. */
public final class VanillaCommandTreeExporter {
    public static void main(String[] args) throws Exception {
        var tree = tree(Commands.CommandSelection.valueOf(args[1]));
        Files.writeString(Path.of(args[0]).resolve("tree.json"), tree.toString());
    }

    static com.google.gson.JsonObject tree(Commands.CommandSelection selection) {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var dispatcher = new CommandDispatcher<CommandSourceStack>();
        var context = selection == Commands.CommandSelection.ALL
            ? Commands.createValidationContext() : CommandBuildContext.simple(FeatureFlags.VANILLA_SET);
        Commands.registerVanillaCommands(dispatcher, selection, context);
        return ArgumentUtils.serializeNodeToJson(dispatcher, dispatcher.getRoot());
    }
}
