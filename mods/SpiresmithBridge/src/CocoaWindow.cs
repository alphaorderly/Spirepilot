using System;
using System.Runtime.InteropServices;
using Godot;

namespace SpiresmithBridge;

// AppKit positions are measured in points with Y increasing upwards. Map to egui's top-left desktop space.
internal static class CocoaWindow {
    [StructLayout(LayoutKind.Sequential)] private struct Rect { public double X, Y, Width, Height; }
    private const string ObjC = "/usr/lib/libobjc.A.dylib";
    [DllImport(ObjC)] private static extern nint sel_registerName(string name);
    [DllImport(ObjC)] private static extern nint objc_getClass(string name);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")] private static extern nint Send(nint receiver, nint selector);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")] private static extern byte IsKind(nint receiver, nint selector, nint cls);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")] private static extern double Number(nint receiver, nint selector);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")] private static extern Rect GetRect(nint receiver, nint selector);
    [DllImport(ObjC, EntryPoint = "objc_msgSend")] private static extern Rect MapRect(nint receiver, nint selector, Rect input);
    [DllImport(ObjC, EntryPoint = "objc_msgSend_stret")] private static extern void GetRectIntel(out Rect result, nint receiver, nint selector);
    [DllImport(ObjC, EntryPoint = "objc_msgSend_stret")] private static extern void MapRectIntel(out Rect result, nint receiver, nint selector, Rect input);

    internal static bool Bounds(Fields row) {
        nint window = (nint)DisplayServer.WindowGetNativeHandle(DisplayServer.HandleType.WindowHandle);
        if (window == 0 || IsKind(window, sel_registerName("isKindOfClass:"), objc_getClass("NSWindow")) == 0) return false;
        nint primary = Send(Send(objc_getClass("NSScreen"), sel_registerName("screens")), sel_registerName("firstObject"));
        if (primary == 0) return false;
        var frame = sel_registerName("frame");
        var convert = sel_registerName("contentRectForFrameRect:");
        Rect screen, content;
        if (RuntimeInformation.ProcessArchitecture == Architecture.X64) {
            GetRectIntel(out screen, primary, frame);
            GetRectIntel(out var outer, window, frame);
            MapRectIntel(out content, window, convert, outer);
        } else {
            screen = GetRect(primary, frame);
            content = MapRect(window, convert, GetRect(window, frame));
        }
        if (content.Width <= 0 || content.Height <= 0) return false;
        row["x"] = (int)Math.Round(content.X);
        row["y"] = (int)Math.Round(screen.Y + screen.Height - content.Y - content.Height);
        row["width"] = (int)Math.Round(content.Width);
        row["height"] = (int)Math.Round(content.Height);
        row["scale"] = Number(window, sel_registerName("backingScaleFactor"));
        row["units"] = "points";
        return true;
    }
}
