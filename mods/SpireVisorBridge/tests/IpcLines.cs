#!/usr/bin/env dotnet
#:property PublishAot=false
#:include ../src/Core/IpcLineReader.cs

using System;
using System.IO;
using System.Text;
using SpireVisorBridge;

string split = new string('a', 8191) + "카드";
var reader = new IpcLineReader(new MemoryStream(Encoding.UTF8.GetBytes(split + "\nhud\npartial")));
if (!reader.TryRead(out var first) || Encoding.UTF8.GetString(first.Span) != split
    || !reader.TryRead(out var next) || !next.Span.SequenceEqual("hud"u8)
    || reader.TryRead(out _))
    throw new Exception("Split, consecutive or incomplete message handling failed.");

var data = new byte[IpcLineReader.MaxBytes + 1];
try {
    new IpcLineReader(new MemoryStream(data)).TryRead(out _);
    throw new Exception("Oversized message accepted.");
} catch (InvalidDataException) { }
data[^1] = (byte)'\n';
if (!new IpcLineReader(new MemoryStream(data)).TryRead(out var max) || max.Length != IpcLineReader.MaxBytes)
    throw new Exception("Message at size limit rejected.");
Console.WriteLine("IPC line checks passed.");
