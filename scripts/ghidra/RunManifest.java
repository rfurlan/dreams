// Emit a reproducible manifest for a bounded Ghidra analysis run.
// Usage: -postScript RunManifest.java <manifest.json> <analysis_timeout>
//        <output_dirs_csv> <scripts_csv>
//@category Dreams
import java.io.*;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import ghidra.app.script.GhidraScript;
import ghidra.framework.Application;

public class RunManifest extends GhidraScript {
    @Override
    public void run() throws Exception {
        String[] args = getScriptArgs();
        if (args.length != 4) {
            printerr("usage: <manifest.json> <analysis_timeout> <output_dirs_csv> <scripts_csv>");
            return;
        }
        String executablePath = currentProgram.getExecutablePath();
        File executable = executablePath == null ? null : new File(executablePath);
        StringBuilder json = new StringBuilder();
        json.append("{\n");
        json.append("  \"ghidra_version\": ").append(q(Application.getApplicationVersion())).append(",\n");
        json.append("  \"ghidra_release\": ").append(q(Application.getApplicationReleaseName())).append(",\n");
        json.append("  \"ghidra_build_date\": ").append(q(Application.getBuildDate())).append(",\n");
        json.append("  \"input\": ").append(q(executablePath)).append(",\n");
        json.append("  \"input_sha256\": ").append(q(sha256(executable))).append(",\n");
        json.append("  \"analysis_timeout_seconds\": ").append(args[1]).append(",\n");
        json.append("  \"scripts\": [");
        String[] scripts = args[3].split(",");
        for (int i = 0; i < scripts.length; i++) {
            if (i != 0) json.append(", ");
            json.append(q(scripts[i].trim()));
        }
        json.append("],\n");
        json.append("  \"outputs\": [");
        boolean first = true;
        for (String dirPath : args[2].split(",")) {
            File dir = new File(dirPath.trim());
            if (!dir.exists()) continue;
            List<File> files = new ArrayList<>();
            collect(dir, files);
            Collections.sort(files, Comparator.comparing(File::getPath));
            for (File file : files) {
                if (!first) json.append(", ");
                first = false;
                json.append("{\"path\": ").append(q(file.getPath()))
                    .append(", \"sha256\": ").append(q(sha256(file)))
                    .append(", \"bytes\": ").append(file.length()).append("}");
            }
        }
        json.append("]\n}\n");
        try (PrintWriter pw = new PrintWriter(new FileWriter(args[0]))) {
            pw.print(json);
        }
        println("wrote " + args[0]);
    }

    private void collect(File dir, List<File> files) {
        File[] children = dir.listFiles();
        if (children == null) return;
        for (File child : children) {
            if (child.isDirectory()) collect(child, files);
            else if (child.isFile()) files.add(child);
        }
    }

    private String sha256(File file) throws Exception {
        if (file == null || !file.isFile()) return "";
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        try (InputStream in = new FileInputStream(file)) {
            byte[] buffer = new byte[1 << 20];
            int read;
            while ((read = in.read(buffer)) > 0) digest.update(buffer, 0, read);
        }
        StringBuilder hex = new StringBuilder();
        for (byte b : digest.digest()) hex.append(String.format("%02x", b));
        return hex.toString();
    }

    private String q(String value) {
        if (value == null) return "null";
        return "\"" + value.replace("\\", "\\\\").replace("\"", "\\\"")
            .replace("\n", "\\n").replace("\r", "\\r") + "\"";
    }
}
