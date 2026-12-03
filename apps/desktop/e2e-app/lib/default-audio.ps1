# Lists the active audio output devices, or makes one the default output device (Windows only). Used by the e2e
# flow that checks playback follows a change of the default output device (add-desktop-shell-and-native-preview 3.2).
#   default-audio.ps1 list            -> one line per device: <id>|<name>|default (or empty)
#   default-audio.ps1 set <id>        -> makes <id> the default for every role (console, multimedia, communications)
# Setting the default uses the system's IPolicyConfig interface, which Windows' own sound settings use.
param([string]$Action = "list", [string]$Id = "")

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;

[ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceEnumerator {
  int EnumAudioEndpoints(int dataFlow, int stateMask, out IMMDeviceCollection devices);
  int GetDefaultAudioEndpoint(int dataFlow, int role, out IMMDevice device);
}
[ComImport, Guid("0BD7A1BE-7A1A-44DB-8397-CC5392387B5E"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDeviceCollection {
  int GetCount(out int count);
  int Item(int index, out IMMDevice device);
}
[ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IMMDevice {
  int Activate(ref Guid iid, int clsCtx, IntPtr activationParams, [MarshalAs(UnmanagedType.IUnknown)] out object iface);
  int OpenPropertyStore(int access, out IPropertyStore store);
  int GetId([MarshalAs(UnmanagedType.LPWStr)] out string id);
}
[ComImport, Guid("886d8eeb-8cf2-4446-8d02-cdba1dbdcf99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IPropertyStore {
  int GetCount(out int count);
  int GetAt(int index, out PropertyKey key);
  int GetValue(ref PropertyKey key, out PropVariant value);
}
[StructLayout(LayoutKind.Sequential)]
struct PropertyKey { public Guid fmtid; public int pid; }
[StructLayout(LayoutKind.Explicit)]
struct PropVariant { [FieldOffset(0)] public short vt; [FieldOffset(8)] public IntPtr p; [FieldOffset(16)] public IntPtr p2; }
[ComImport, Guid("f8679f50-850a-41cf-9c72-430f290290c8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface IPolicyConfig {
  int GetMixFormat(); int GetDeviceFormat(); int ResetDeviceFormat(); int SetDeviceFormat();
  int GetProcessingPeriod(); int SetProcessingPeriod(); int GetShareMode(); int SetShareMode();
  int GetPropertyValue(); int SetPropertyValue();
  int SetDefaultEndpoint([MarshalAs(UnmanagedType.LPWStr)] string id, int role);
  int SetEndpointVisibility();
}
[ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class MMDeviceEnumeratorCom {}
[ComImport, Guid("870af99c-171d-4f9e-af0d-e63df40c2bc9")] class PolicyConfigCom {}

public static class OveAudio {
  static IMMDeviceEnumerator E() { return (IMMDeviceEnumerator)new MMDeviceEnumeratorCom(); }
  static string Name(IMMDevice d) {
    IPropertyStore s; d.OpenPropertyStore(0, out s);
    var key = new PropertyKey { fmtid = new Guid("a45c254e-df1c-4efd-8020-67d146a850e0"), pid = 14 };
    PropVariant v; s.GetValue(ref key, out v);
    return Marshal.PtrToStringUni(v.p);
  }
  public static string[] List() {
    var e = E();
    IMMDevice def; e.GetDefaultAudioEndpoint(0, 1, out def);
    string defId; def.GetId(out defId);
    IMMDeviceCollection c; e.EnumAudioEndpoints(0, 1, out c);
    int n; c.GetCount(out n);
    var lines = new string[n];
    for (int i = 0; i < n; i++) {
      IMMDevice d; c.Item(i, out d);
      string id; d.GetId(out id);
      lines[i] = id + "|" + Name(d) + "|" + (id == defId ? "default" : "");
    }
    return lines;
  }
  public static void SetDefault(string id) {
    var p = (IPolicyConfig)new PolicyConfigCom();
    for (int role = 0; role < 3; role++) Marshal.ThrowExceptionForHR(p.SetDefaultEndpoint(id, role));
  }
}
"@

if ($Action -eq "set") { [OveAudio]::SetDefault($Id) } else { [OveAudio]::List() }
