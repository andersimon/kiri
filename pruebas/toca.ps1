# Pregunta a la ventana, como hace Windows antes de cada clic, que hay en ese punto de la barra: 9 agrandar,
# 8 minimizar, 20 cerrar, 2 la barra (para moverla) y 1 nada especial. No mueve el raton ni pulsa.
param([int]$id, [int]$x, [int]$y, [int]$ms = 1200)
Add-Type -TypeDefinition @'
using System; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class Toca {
  [StructLayout(LayoutKind.Sequential)] struct Punto { public int x, y; }
  [DllImport("user32")] static extern bool ClientToScreen(IntPtr h, ref Punto p);
  [DllImport("user32")] static extern IntPtr SendMessageTimeoutW(IntPtr h, int m, IntPtr w, IntPtr l, uint f, uint t, out IntPtr s);
  public static string Mira(IntPtr h, int x, int y, int ms) {
    var p = new Punto { x = x, y = y }; ClientToScreen(h, ref p);
    var l = (IntPtr)((p.y << 16) | (p.x & 0xffff)); var cuenta = new SortedDictionary<long, int>();
    var reloj = System.Diagnostics.Stopwatch.StartNew();
    while (reloj.ElapsedMilliseconds < ms) {
      IntPtr s; long d = SendMessageTimeoutW(h, 0x84, IntPtr.Zero, l, 2, 1000, out s) == IntPtr.Zero ? -1 : (long)s;
      cuenta[d] = cuenta.ContainsKey(d) ? cuenta[d] + 1 : 1; System.Threading.Thread.Sleep(3);
    }
    var sale = ""; foreach (var par in cuenta) sale += par.Key + ":" + par.Value + " "; return sale.Trim();
  }
}
'@
[Toca]::Mira((Get-Process -Id $id).MainWindowHandle, $x, $y, $ms)
