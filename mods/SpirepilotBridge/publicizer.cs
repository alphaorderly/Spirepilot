// Vendored from YuuLuo/spirenet (MIT License): host/tools/Publicizer/Program.cs
// Rewrites ONLY accessibility bits of TypeDef / Field / MethodDef metadata rows in a temporary
// compile-time copy of sts2.dll. The game's sts2.dll on disk is never modified.
using System;
using System.Collections.Generic;
using System.IO;
using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using System.Reflection.PortableExecutable;
using System.Security.Cryptography;

namespace SpirepilotBridge.Tools;

public static class PublicizerProgram
{
    public static int Main(string[] args)
    {
        if (args.Length < 2)
        {
            Console.Error.WriteLine("usage: publicizer <input.dll> <output.dll>");
            return 1;
        }
        string input = Path.GetFullPath(args[0]);
        string output = Path.GetFullPath(args[1]);
        if (string.Equals(input, output, StringComparison.OrdinalIgnoreCase))
        {
            Console.Error.WriteLine("Publicizer: refusing to overwrite the input assembly.");
            return 1;
        }
        byte[] bytes = File.ReadAllBytes(input);
        int types = 0, fields = 0, methods = 0, skippedEventFields = 0;
        byte[] patched = (byte[])bytes.Clone();
        using (PEReader pe = new PEReader(new MemoryStream(bytes)))
        {
            MetadataReader md = pe.GetMetadataReader();
            int mdStart = pe.PEHeaders.MetadataStartOffset;

            // Keep backing fields of field-like events private to avoid CS0229 ambiguity.
            HashSet<int> keep = new HashSet<int>();
            foreach (TypeDefinitionHandle th in md.TypeDefinitions)
            {
                TypeDefinition td = md.GetTypeDefinition(th);
                HashSet<string>? eventNames = null;
                foreach (EventDefinitionHandle eh in td.GetEvents())
                {
                    (eventNames ??= new HashSet<string>(StringComparer.Ordinal)).Add(md.GetString(md.GetEventDefinition(eh).Name));
                }
                if (eventNames == null)
                {
                    continue;
                }
                foreach (FieldDefinitionHandle fh in td.GetFields())
                {
                    if (eventNames.Contains(md.GetString(md.GetFieldDefinition(fh).Name)))
                    {
                        keep.Add(MetadataTokens.GetRowNumber(fh));
                    }
                }
            }

            int typeOff = mdStart + md.GetTableMetadataOffset(TableIndex.TypeDef);
            int typeRow = md.GetTableRowSize(TableIndex.TypeDef);
            int typeCount = md.GetTableRowCount(TableIndex.TypeDef);
            for (int r = 1; r < typeCount; r++)
            {
                int o = typeOff + r * typeRow;
                uint flags = BitConverter.ToUInt32(patched, o);
                uint vis = flags & (uint)TypeAttributes.VisibilityMask;
                uint want = vis <= (uint)TypeAttributes.Public ? (uint)TypeAttributes.Public : (uint)TypeAttributes.NestedPublic;
                if (vis != want)
                {
                    flags = (flags & ~(uint)TypeAttributes.VisibilityMask) | want;
                    BitConverter.TryWriteBytes(new Span<byte>(patched, o, 4), flags);
                    types++;
                }
            }

            int fieldOff = mdStart + md.GetTableMetadataOffset(TableIndex.Field);
            int fieldRow = md.GetTableRowSize(TableIndex.Field);
            int fieldCount = md.GetTableRowCount(TableIndex.Field);
            for (int r = 0; r < fieldCount; r++)
            {
                if (keep.Contains(r + 1))
                {
                    skippedEventFields++;
                    continue;
                }
                int o = fieldOff + r * fieldRow;
                ushort flags = BitConverter.ToUInt16(patched, o);
                if ((flags & (ushort)FieldAttributes.FieldAccessMask) != (ushort)FieldAttributes.Public)
                {
                    flags = (ushort)((flags & ~(ushort)FieldAttributes.FieldAccessMask) | (ushort)FieldAttributes.Public);
                    BitConverter.TryWriteBytes(new Span<byte>(patched, o, 2), flags);
                    fields++;
                }
            }

            int methodOff = mdStart + md.GetTableMetadataOffset(TableIndex.MethodDef);
            int methodRow = md.GetTableRowSize(TableIndex.MethodDef);
            int methodCount = md.GetTableRowCount(TableIndex.MethodDef);
            for (int r = 0; r < methodCount; r++)
            {
                int o = methodOff + r * methodRow + 6;
                ushort flags = BitConverter.ToUInt16(patched, o);
                if ((flags & (ushort)MethodAttributes.MemberAccessMask) != (ushort)MethodAttributes.Public)
                {
                    flags = (ushort)((flags & ~(ushort)MethodAttributes.MemberAccessMask) | (ushort)MethodAttributes.Public);
                    BitConverter.TryWriteBytes(new Span<byte>(patched, o, 2), flags);
                    methods++;
                }
            }
        }

        using (PEReader check = new PEReader(new MemoryStream(patched)))
        {
            MetadataReader md = check.GetMetadataReader();
            foreach (TypeDefinitionHandle th in md.TypeDefinitions)
            {
                _ = md.GetString(md.GetTypeDefinition(th).Name);
            }
        }

        Directory.CreateDirectory(Path.GetDirectoryName(output)!);
        File.WriteAllBytes(output, patched);
        string sha = Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
        Console.WriteLine($"Publicized {Path.GetFileName(input)} (sha256={sha[..12]}): types={types} fields={fields} methods={methods}");
        return 0;
    }
}
