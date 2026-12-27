# Pone el lobo en el escritorio y en el menu Inicio. Se puede repetir: deja los dos como nuevos.
# Llevan el mismo nombre interno que la ventana ("Lup"), para que Windows sepa que son lo mismo
# al anclarlo en la barra de tareas. Sin acentos en el codigo: PowerShell 5.1 los rompe.
$ErrorActionPreference = 'Stop'
$programa = Join-Path $PSScriptRoot 'Lup.exe'
if (-not (Test-Path $programa)) { throw "Falta $programa. Antes, ./poner-al-dia.sh" }

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.ComTypes;

public static class Acceso
{
    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    struct Clave { public Guid Familia; public uint Numero; }

    [StructLayout(LayoutKind.Sequential)]
    struct Valor { public ushort Tipo; public ushort A, B, C; public IntPtr Texto; public IntPtr Sobra; }

    [ComImport, InterfaceType(ComInterfaceType.InterfaceIsIUnknown), Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99")]
    interface IPropertyStore
    {
        void GetCount(out uint cuantas);
        void GetAt(uint cual, out Clave clave);
        void GetValue(ref Clave clave, out Valor valor);
        void SetValue(ref Clave clave, ref Valor valor);
        void Commit();
    }

    static Clave Identidad()
    {
        return new Clave { Familia = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), Numero = 5 };
    }

    static object Abre(string archivo, int modo)
    {
        object enlace = Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("00021401-0000-0000-C000-000000000046")));
        ((IPersistFile)enlace).Load(archivo, modo);
        return enlace;
    }

    public static void Pon(string archivo, string identidad)
    {
        object enlace = Abre(archivo, 2);
        Clave clave = Identidad();
        Valor valor = new Valor { Tipo = 31, Texto = Marshal.StringToCoTaskMemUni(identidad) };
        try
        {
            ((IPropertyStore)enlace).SetValue(ref clave, ref valor);
            ((IPropertyStore)enlace).Commit();
            ((IPersistFile)enlace).Save(archivo, true);
        }
        finally { Marshal.FreeCoTaskMem(valor.Texto); }
    }

    public static string Lee(string archivo)
    {
        Clave clave = Identidad();
        Valor valor;
        ((IPropertyStore)Abre(archivo, 0)).GetValue(ref clave, out valor);
        return valor.Tipo == 31 ? Marshal.PtrToStringUni(valor.Texto) : "";
    }
}
'@

$concha = New-Object -ComObject WScript.Shell
foreach ($sitio in 'Desktop', 'Programs') {
    $archivo = Join-Path ([Environment]::GetFolderPath($sitio)) 'Lup.lnk'
    $acceso = $concha.CreateShortcut($archivo)
    $acceso.TargetPath = $programa
    $acceso.WorkingDirectory = $PSScriptRoot
    $acceso.IconLocation = "$programa,0"
    $acceso.Description = 'Trabajar con muchas IA a la vez'
    $acceso.Save()
    [Acceso]::Pon($archivo, 'Lup')
    "$archivo -> $($concha.CreateShortcut($archivo).TargetPath) [$([Acceso]::Lee($archivo))]"
}
