// Store and read the OpenAI API key in Windows Credential Manager (a generic credential, encrypted by Windows
// for this user). PowerShell compiles a small CredRead/CredWrite wrapper. The script goes in as an encoded command;
// the secret travels over stdin/stdout only, never on a command line.
import { spawn } from "node:child_process";

export const TARGET = "Spiresmith/OpenAI API key";

const WRAPPER = String.raw`
$ProgressPreference = 'SilentlyContinue'
$ErrorActionPreference = 'Stop'
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Text;
public static class SpiresmithCredential {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct CREDENTIAL {
    public uint Flags; public uint Type; public string TargetName; public string Comment;
    public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten;
    public uint CredentialBlobSize; public IntPtr CredentialBlob; public uint Persist;
    public uint AttributeCount; public IntPtr Attributes; public string TargetAlias; public string UserName;
  }
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CredWrite(ref CREDENTIAL credential, uint flags);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CredRead(string target, uint type, uint flags, out IntPtr credential);
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CredDelete(string target, uint type, uint flags);
  [DllImport("advapi32.dll")] static extern void CredFree(IntPtr buffer);
  public static void Write(string target, string secret) {
    byte[] bytes = Encoding.Unicode.GetBytes(secret);
    var credential = new CREDENTIAL { Type = 1, TargetName = target, Persist = 2, UserName = Environment.UserName,
      CredentialBlobSize = (uint)bytes.Length, CredentialBlob = Marshal.AllocCoTaskMem(bytes.Length) };
    Marshal.Copy(bytes, 0, credential.CredentialBlob, bytes.Length);
    try { if (!CredWrite(ref credential, 0)) throw new System.ComponentModel.Win32Exception(); }
    finally { Marshal.FreeCoTaskMem(credential.CredentialBlob); }
  }
  public static string Read(string target) {
    IntPtr pointer;
    if (!CredRead(target, 1, 0, out pointer)) return null;
    try {
      var credential = (CREDENTIAL)Marshal.PtrToStructure(pointer, typeof(CREDENTIAL));
      return Marshal.PtrToStringUni(credential.CredentialBlob, (int)credential.CredentialBlobSize / 2);
    } finally { CredFree(pointer); }
  }
  public static bool Delete(string target) { return CredDelete(target, 1, 0); }
}
'@
`;

function powershell(script, input = "") {
  return new Promise((resolve, reject) => {
    const encoded = Buffer.from(WRAPPER + script, "utf16le").toString("base64");
    const child = spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-EncodedCommand", encoded], { windowsHide: true });
    let out = "", err = "";
    child.stdout.on("data", d => { out += d; });
    child.stderr.on("data", d => { err += d; });
    child.on("error", reject);
    // A non-interactive PowerShell reports errors as CLIXML on stderr; keep only the message text.
    const message = () => [...err.matchAll(/<S S="Error">([^<]*)<\/S>/g)].map(m => m[1].replace(/_x000D__x000A_/g, " ")).join("").trim();
    child.on("close", code => code === 0 ? resolve(out) : reject(Error(message() || `PowerShell exited with ${code}`)));
    child.stdin.end(input);
  });
}

const quoted = text => "'" + text.replace(/'/g, "''") + "'";

export async function readKey() {
  const out = await powershell(`$v = [SpiresmithCredential]::Read(${quoted(TARGET)}); if ($v) { [Console]::Out.Write($v) }\n`);
  return out.trim() || null;
}

export async function writeKey(secret) {
  if (!/^\S+$/.test(secret)) throw Error("The key must be one line without spaces.");
  await powershell(`$secret = [Console]::In.ReadToEnd().Trim()\n[SpiresmithCredential]::Write(${quoted(TARGET)}, $secret)\n`, secret);
}

export async function deleteKey() {
  const out = await powershell(`[Console]::Out.Write([SpiresmithCredential]::Delete(${quoted(TARGET)}))\n`);
  return out.trim() === "True";
}
