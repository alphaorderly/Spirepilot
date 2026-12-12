using System;
using System.IO;

namespace SpireVisorBridge;

// Keep split UTF-8 sequences intact. The returned bytes are valid until the next read.
internal sealed class IpcLineReader(Stream stream) {
    internal const int MaxBytes = 4 * 1024 * 1024;
    private readonly byte[] buffer = new byte[8192];
    private readonly MemoryStream line = new();
    private int start, end;

    public bool TryRead(out ReadOnlyMemory<byte> message) {
        message = default;
        line.SetLength(0);
        while (true) {
            if (start == end) {
                start = 0;
                end = stream.Read(buffer, 0, buffer.Length);
                if (end == 0) return false; // Ignore a partial message on disconnect.
            }
            int newline = Array.IndexOf(buffer, (byte)'\n', start, end - start);
            int length = (newline < 0 ? end : newline) - start;
            if (line.Length + length > MaxBytes)
                throw new InvalidDataException("IPC message exceeds 4 MiB.");
            line.Write(buffer, start, length);
            start += length;
            if (newline < 0) continue;
            start++;
            message = line.GetBuffer().AsMemory(0, (int)line.Length);
            return true;
        }
    }
}
