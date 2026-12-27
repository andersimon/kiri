# Mantiene apretada una tecla de verdad en la ventana de un programa. La usa maneja.mjs.
# Con -cada 33 la repite, como hace Windows pasado medio segundo.
param([int]$id,[int]$vk=13,[int]$ms=1300,[int]$scan=28,[int]$cada=0)
Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public class K{[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);}'
$h=(Get-Process -Id $id).MainWindowHandle
[K]::PostMessage($h,0x100,[IntPtr]$vk,[IntPtr](1 + $scan*65536))|Out-Null
$reloj=[Diagnostics.Stopwatch]::StartNew()
if($cada -gt 0){
  Start-Sleep -Milliseconds ([Math]::Min(500,$ms))
  while($reloj.ElapsedMilliseconds -lt $ms){
    [K]::PostMessage($h,0x100,[IntPtr]$vk,[IntPtr](0x40000001 + $scan*65536))|Out-Null
    Start-Sleep -Milliseconds $cada
  }
}else{ Start-Sleep -Milliseconds $ms }
[K]::PostMessage($h,0x101,[IntPtr]$vk,[IntPtr]([long]3221225473 + $scan*65536))|Out-Null
"tecla $vk durante $ms ms en $h"
