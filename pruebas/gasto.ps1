# Cuánto gasta kiri: lo abre fuera de la pantalla con una memoria de prueba y mide el procesador, en tanto por
# ciento de un núcleo. Con -escribe manda ese mensaje antes de medir (la memoria tiene que llevarla la IA de mentira).
param([string]$exe,[string]$datos,[string]$carpeta,[string]$ventana='-4000,100,3400,1390',[string]$escribe='',
  [int]$segundos=20,[int]$espera=5)
Add-Type -TypeDefinition 'using System;using System.Runtime.InteropServices;public class V{[DllImport("user32.dll")]public static extern bool PostMessage(IntPtr h,uint m,IntPtr w,IntPtr l);}'
$env:KIRI_DATOS=$datos; $env:KIRI_VENTANA=$ventana
$p=Start-Process -FilePath $exe -ArgumentList ('"'+$carpeta+'"') -PassThru
$t=[Diagnostics.Stopwatch]::StartNew()
while($p.MainWindowHandle -eq 0 -and $t.ElapsedMilliseconds -lt 8000){Start-Sleep -Milliseconds 20;$p.Refresh()}
Start-Sleep -Seconds $espera
if($escribe){
  $h=$p.MainWindowHandle
  foreach($letra in $escribe.ToCharArray()){[V]::PostMessage($h,0x102,[IntPtr][int]$letra,[IntPtr]1)|Out-Null;Start-Sleep -Milliseconds 30}
  [V]::PostMessage($h,0x100,[IntPtr]13,[IntPtr](1+28*65536))|Out-Null
  [V]::PostMessage($h,0x101,[IntPtr]13,[IntPtr]([long]3221225473+28*65536))|Out-Null
  Start-Sleep -Milliseconds 1500
}
$p.Refresh(); $c0=$p.TotalProcessorTime.TotalMilliseconds; $m0=$t.Elapsed.TotalMilliseconds
$partes=for($i=0;$i -lt $segundos/2;$i++){
  $p.Refresh(); $c=$p.TotalProcessorTime.TotalMilliseconds; $m=$t.Elapsed.TotalMilliseconds
  Start-Sleep -Milliseconds 2000; $p.Refresh()
  '{0:n1}' -f (($p.TotalProcessorTime.TotalMilliseconds-$c)/($t.Elapsed.TotalMilliseconds-$m)*100)
}
$media=($p.TotalProcessorTime.TotalMilliseconds-$c0)/($t.Elapsed.TotalMilliseconds-$m0)*100
"{0:n2} % de un nucleo, {1:n0} MB  ({2})" -f $media,($p.WorkingSet64/1MB),($partes -join ' ')
# Con algo a medias preguntaria antes de cerrarse, y aqui no hay nadie para contestar.
if($escribe){$p.Kill()}else{$p.CloseMainWindow()|Out-Null}
$p.WaitForExit(8000)|Out-Null
