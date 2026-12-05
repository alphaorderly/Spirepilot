using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection.Metadata;
using System.Reflection.PortableExecutable;

// Read only metadata. Loading the game or resolving its native libraries isn't necessary.
internal static class BindingCheck {
    public static int Main(string[] args) {
        using var game = File.OpenRead(args[0]);
        using var pe = new PEReader(game);
        var metadata = pe.GetMetadataReader();
        var types = new Dictionary<string, HashSet<string>>(StringComparer.Ordinal);
        foreach (var handle in metadata.TypeDefinitions) {
            var type = metadata.GetTypeDefinition(handle);
            if (!metadata.GetString(type.Namespace).StartsWith("MegaCrit.Sts2.", StringComparison.Ordinal)) continue;
            var name = metadata.GetString(type.Name);
            if (!types.TryGetValue(name, out var members)) types[name] = members = new(StringComparer.Ordinal);
            foreach (var field in type.GetFields()) members.Add(metadata.GetString(metadata.GetFieldDefinition(field).Name));
            foreach (var prop in type.GetProperties()) members.Add(metadata.GetString(metadata.GetPropertyDefinition(prop).Name));
            foreach (var method in type.GetMethods()) members.Add(metadata.GetString(metadata.GetMethodDefinition(method).Name));
        }
        int missing = 0;
        foreach (string line in File.ReadAllLines(args[1])) {
            var entry = line.Split('\t');
            string[] name = entry[1].Split('.');
            if (types.TryGetValue(name[0], out var members) && (name.Length == 1 || members.Contains(name[1]))) continue;
            Console.Error.WriteLine($"{entry[0]}: missing game binding {entry[1]}");
            missing++;
        }
        return missing == 0 ? 0 : 1;
    }
}
