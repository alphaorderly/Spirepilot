#!/usr/bin/env dotnet
#:property PublishAot=false
#:include ../src/Theme/RibbonLayout.cs

// Run with: dotnet run --file mods/SpireVisorBridge/tests/RibbonWidth.cs
using System;
using SpireVisorBridge;

foreach (float card in new[] { 96f, 120f, 129f, 130f, 160f, 220f, 500f }) {
    if (!RibbonLayout.TryWidth(card, 64f, out float width)
        || width < 80f || width > Math.Min(212f, card * 0.96f))
        throw new Exception($"Ribbon does not fit card width {card}.");
}
if (RibbonLayout.TryWidth(96f, 90f, out _) || RibbonLayout.TryWidth(float.NaN, 40f, out _))
    throw new Exception("A ribbon that cannot fit must be omitted.");
Console.WriteLine("Ribbon width checks passed.");
