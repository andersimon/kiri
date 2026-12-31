# Puts kiri on the desktop and in the Start menu: kiri-studio.exe if there is one here, kiri.exe if not. It can be run
# again: both shortcuts are left as new. They carry the same internal name as the window ("kiri"), so that Windows knows
# they are the same when pinned to the taskbar. No accents in this file: PowerShell 5.1 breaks them.
$ErrorActionPreference = 'Stop'
$program = Join-Path $PSScriptRoot 'kiri-studio.exe'
if (-not (Test-Path $program)) { $program = Join-Path $PSScriptRoot 'kiri.exe' }
if (-not (Test-Path $program)) { throw "$program is missing. First, ./poner-al-dia.sh" }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;

public static class Shortcut
{
    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    struct Key { public Guid Family; public uint Id; }

    [StructLayout(LayoutKind.Sequential)]
    struct Value { public ushort Type; public ushort A, B, C; public IntPtr Text; public IntPtr Rest; }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
    interface IPropertyStore
    {
        void GetCount(out uint count);
        void GetAt(uint at, out Key key);
        void GetValue(ref Key key, out Value value);
        void SetValue(ref Key key, ref Value value);
        void Commit();
    }

    static Key Identity()
    {
        return new Key { Family = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Id = 5 };
    }

    static object Open(string file, int mode)
    {
        object link = Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("00021401-0000-0000-C000-000000000046")));
        ((IPersistFile)link).Load(file, mode);
        return link;
    }

    public static void Set(string file, string identity)
    {
        object link = Open(file, 2);
        Key key = Identity();
        Value value = new Value { Type = 31, Text = Marshal.StringToCoTaskMemUni(identity) };
        try
        {
            ((IPropertyStore)link).SetValue(ref key, ref value);
            ((IPropertyStore)link).Commit();
            ((IPersistFile)link).Save(file, true);
        }
        finally { Marshal.FreeCoTaskMem(value.Text); }
    }

    public static string Get(string file)
    {
        Key key = Identity();
        Value value;
        ((IPropertyStore)Open(file, 0)).GetValue(ref key, out value);
        return value.Type == 31 ? Marshal.PtrToStringUni(value.Text) : "";
    }
}
'@

$shell = New-Object -ComObject WScript.Shell
foreach ($place in 'Desktop', 'Programs') {
    $file = Join-Path ([Environment]::GetFolderPath($place)) 'kiri.lnk'
    $link = $shell.CreateShortcut($file)
    $link.TargetPath = $program
    $link.WorkingDirectory = $PSScriptRoot
    $link.IconLocation = "$program,0"
    $link.Description = 'Work with many AIs at once'
    $link.Save()
    [Shortcut]::Set($file, 'kiri')
    "$file -> $($shell.CreateShortcut($file).TargetPath) [$([Shortcut]::Get($file))]"
}
