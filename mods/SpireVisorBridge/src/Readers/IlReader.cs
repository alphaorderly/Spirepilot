using System;
using System.Collections.Generic;
using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.CompilerServices;

namespace SpireVisorBridge;

// Shared managed IL disassembler and async MoveNext unwrapper used by CardEffectReader and MonsterPatternReader.
internal static class IlReader {
    internal readonly record struct IlInstr(OpCode OpCode, object? Operand, int Offset = 0, int? Target = null);

    private static readonly OpCode[] SingleByteOpCodes = new OpCode[0x100];
    private static readonly OpCode[] MultiByteOpCodes = new OpCode[0x100];

    static IlReader() {
        foreach (var field in typeof(OpCodes).GetFields(BindingFlags.Public | BindingFlags.Static)) {
            if (field.GetValue(null) is not OpCode op) continue;
            var val = unchecked((ushort)op.Value);
            if (val < 0x100) SingleByteOpCodes[val] = op;
            else if ((val & 0xff00) == 0xfe00) MultiByteOpCodes[val & 0xff] = op;
        }
    }

    public static MethodInfo? UnwrapAsyncMoveNext(MethodInfo method) {
        var asyncType = method.GetCustomAttribute<AsyncStateMachineAttribute>()?.StateMachineType;
        if (asyncType?.GetMethod("MoveNext", BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic) is { } moveNext
            && moveNext != method) {
            return moveNext;
        }
        return null;
    }

    public static List<IlInstr> Read(MethodBase method) {
        var list = new List<IlInstr>();
        byte[]? il;
        try { il = method.GetMethodBody()?.GetILAsByteArray(); } catch (Exception) { return list; }
        if (il == null || il.Length == 0) return list;

        Type[]? typeArgs = null;
        Type[]? methodArgs = null;
        try {
            if (method.DeclaringType is { IsGenericType: true } dt) typeArgs = dt.GetGenericArguments();
            if (method is MethodInfo mi && mi.IsGenericMethod) methodArgs = mi.GetGenericArguments();
        } catch (Exception) { }

        int offset = 0;
        while (offset < il.Length) {
            int start = offset;
            int? branchTarget = null;
            byte b = il[offset++];
            OpCode op;
            if (b == 0xfe) {
                if (offset >= il.Length) break;
                op = MultiByteOpCodes[il[offset++]];
            } else {
                op = SingleByteOpCodes[b];
            }
            object? operand = null;
            try {
                switch (op.OperandType) {
                    case OperandType.InlineNone: break;
                    case OperandType.ShortInlineBrTarget:
                        if (offset + 1 > il.Length) return list;
                        branchTarget = offset + 1 + (sbyte)il[offset];
                        offset += 1;
                        break;
                    case OperandType.ShortInlineVar:
                        if (offset + 1 > il.Length) return list;
                        operand = (int)il[offset++];
                        break;
                    case OperandType.ShortInlineI:
                        if (offset + 1 > il.Length) return list;
                        operand = (int)(sbyte)il[offset++];
                        break;
                    case OperandType.InlineVar:
                        if (offset + 2 > il.Length) return list;
                        operand = (int)BitConverter.ToUInt16(il, offset); offset += 2;
                        break;
                    case OperandType.InlineBrTarget:
                        if (offset + 4 > il.Length) return list;
                        branchTarget = offset + 4 + BitConverter.ToInt32(il, offset);
                        offset += 4;
                        break;
                    case OperandType.ShortInlineR:
                        if (offset + 4 > il.Length) return list;
                        offset += 4;
                        break;
                    case OperandType.InlineI:
                        if (offset + 4 > il.Length) return list;
                        operand = BitConverter.ToInt32(il, offset); offset += 4;
                        break;
                    case OperandType.InlineI8:
                    case OperandType.InlineR:
                        if (offset + 8 > il.Length) return list;
                        offset += 8;
                        break;
                    case OperandType.InlineSwitch:
                        if (offset + 4 > il.Length) return list;
                        int count = BitConverter.ToInt32(il, offset);
                        if (count < 0 || (long)offset + 4L + (long)count * 4L > il.Length) return list;
                        offset += 4 + count * 4;
                        break;
                    case OperandType.InlineString:
                    case OperandType.InlineSig:
                        if (offset + 4 > il.Length) return list;
                        offset += 4;
                        break;
                    case OperandType.InlineMethod:
                        if (offset + 4 > il.Length) return list;
                        operand = method.Module.ResolveMethod(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                    case OperandType.InlineField:
                        if (offset + 4 > il.Length) return list;
                        operand = method.Module.ResolveField(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                    case OperandType.InlineType:
                        if (offset + 4 > il.Length) return list;
                        operand = method.Module.ResolveType(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                    case OperandType.InlineTok:
                        if (offset + 4 > il.Length) return list;
                        operand = method.Module.ResolveMember(BitConverter.ToInt32(il, offset), typeArgs, methodArgs);
                        offset += 4;
                        break;
                }
            } catch (Exception) { break; }
            list.Add(new IlInstr(op, operand, start, branchTarget));
        }
        return list;
    }
}
