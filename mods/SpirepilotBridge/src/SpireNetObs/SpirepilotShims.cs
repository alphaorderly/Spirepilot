using System;
using System.Collections.Generic;
using Godot;
using SpireHost.Driver;

namespace SpireAdvisor
{
    /// <summary>Redirects vendored SpireAdvisor diagnostics to SpirepilotBridge's logger.</summary>
    public static class Log
    {
        public static string Dir = "";

        public static void Open(string dir) { Dir = dir; }

        public static void Info(string s)
        {
            try { Console.WriteLine("[Spirepilot][SpireNetObs] " + s); } catch { }
        }

        public static void Warn(string s) => SpirepilotBridge.Diagnostics.Warn("spirenet-obs", s);

        public static void Error(string s) => SpirepilotBridge.Diagnostics.Warn("spirenet-obs-err", s);
    }
}

namespace SpireAdvisor.Game
{
    /// <summary>
    /// Minimal read-only Godot tree traversal helper (replaces SpireAdvisor's Assist.FindAll without
    /// pulling in any click-injection or auto-play code).
    /// </summary>
    internal static class Assist
    {
        public static List<T> FindAll<T>(Node? root) where T : Node
        {
            List<T> result = new List<T>();
            if (root == null) return result;
            Queue<Node> q = new Queue<Node>();
            q.Enqueue(root);
            while (q.Count > 0)
            {
                Node cur = q.Dequeue();
                if (cur is T match) result.Add(match);
                int count = cur.GetChildCount();
                for (int i = 0; i < count; i++)
                {
                    Node? child = cur.GetChild(i);
                    if (child != null) q.Enqueue(child);
                }
            }
            return result;
        }
    }

    /// <summary>Hook bridge so DrawKnowledgeTracker queries SpirepilotBridge's active RunContext.</summary>
    public static class SpirepilotRunContextBridge
    {
        public static Func<bool, RunContext?>? Provider;
    }
}
