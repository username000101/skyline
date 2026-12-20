package dev.horizonlab.parity;

import com.google.gson.JsonObject;
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.commands.Commands;

/** Keep the complete serialized provider, including ordered literal values. */
public final class VanillaCommandSuggestionsExporter {
    private static void visit(JsonObject node, String path, BufferedWriter out) throws IOException {
        if (node.has("custom_suggestion")) {
            out.write(path + "\t" + node.get("custom_suggestion"));
            out.newLine();
        }
        if (node.has("children")) {
            for (var entry : node.getAsJsonObject("children").entrySet()) {
                var child = path.isEmpty() ? entry.getKey() : path + " " + entry.getKey();
                visit(entry.getValue().getAsJsonObject(), child, out);
            }
        }
    }

    public static void main(String[] args) throws Exception {
        var tree = VanillaCommandTreeExporter.tree(Commands.CommandSelection.ALL);
        try (var out = Files.newBufferedWriter(Path.of(args[0]))) {
            visit(tree, "", out);
        }
    }
}
