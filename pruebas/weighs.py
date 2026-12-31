"""What kiri's window spends in each scene: processor, graphics card and memory of its own process, with fake AIs.

  RUSTUP_TOOLCHAIN=1.101.0 ./compilar.sh build --release --features measure
  python pruebas/weighs.py before.exe after.exe        the same scenes, and the difference

ONLY="writes,thinks" leaves only the scenes with one of those words. The programs go through each scene at the same time, so that the computer is as busy for one as for the other.
"""
import os
import statistics
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
THREE = 'memoria {"mesa":[[1],[2],[3]],"piezas":120}\npausa 2500\n'
# What is done before measuring, and how many seconds after that it starts.
SCENES = {
    "three chats, nothing going on": (THREE, 3),
    "three chats, a while like that": (THREE, 60),
    "one of the three writes": (THREE + "type trabaja 45\nkey enter\n", 9),
    "one of the three writes fast": ('entorno {"KIRI_PACE":"20"}\n' + THREE + "type trabaja 45\nkey enter\n", 9),
    "one of the three thinks": (THREE + "type piensa 45\nkey enter\n", 9),
    "one chat, nothing going on": (THREE.replace("[1],[2],[3]", "[1]"), 3),
}
if os.environ.get("ONLY"):
    SCENES = {name: scene for name, scene in SCENES.items() if any(part in name for part in os.environ["ONLY"].split(","))}
MEASURES = 12
PS = ("$g=(Get-Counter '\\GPU Engine(pid_{pid}_*)\\Utilization Percentage' -ErrorAction SilentlyContinue).CounterSamples"
      " | Measure-Object CookedValue -Sum; $p=Get-Process -Id {pid}; '{{0}} {{1}} {{2}} {{3}}' -f [long]$p.TotalProcessorTime.TotalMilliseconds,"
      "$p.PrivateMemorySize64,$p.WorkingSet64,[math]::Round($g.Sum,2)")


def asks(pid):
    out = subprocess.run(["powershell", "-NoProfile", "-Command", PS.format(pid=pid)], capture_output=True, text=True)
    cpu, private, working, gpu = out.stdout.replace(",", ".").split()
    return time.monotonic(), int(cpu), int(private) / 2**20, int(working) / 2**20, float(gpu)


def pid_of(program):
    """The window's own process: the first one with that very file."""
    ask = f"(Get-CimInstance Win32_Process | Where-Object {{ $_.ExecutablePath -eq '{program}' }} | Sort-Object CreationDate | Select-Object -First 1).ProcessId"
    for _ in range(20):
        out = subprocess.run(["powershell", "-NoProfile", "-Command", ask], capture_output=True, text=True).stdout.strip()
        if out:
            return int(out)
        time.sleep(0.5)
    raise SystemExit(f"{program} did not open")


def measures(exe, which, name, results):
    before, wait = SCENES[name]
    script = os.path.join(tempfile.mkdtemp(prefix="kiri-weighs-"), f"weighs-{which}-{list(SCENES).index(name)}.txt")
    with open(script, "w", encoding="utf-8", newline="\n") as f:
        f.write(before + f"pausa {(wait + MEASURES) * 1000}\nscreenshot seen.png\npausa 8000\ncierra\n")
    env = dict(os.environ, KIRI_EXE=os.path.abspath(exe), TAM="1920x1040")
    place = os.path.join(HERE, "fotos", os.path.basename(script)[:-4], "kiri-prueba.exe")
    run = subprocess.Popen(["node", os.path.join(HERE, "maneja.mjs"), script, tempfile.mkdtemp()], env=env,
                           stdout=open(script + ".log", "w"), stderr=subprocess.STDOUT)
    try:
        pid = pid_of(place)
        time.sleep(3 + wait)
        at, cpu, *_ = asks(pid)
        time.sleep(MEASURES)
        then, cpu_then, private, working, gpu = asks(pid)
        results[name] = ((cpu_then - cpu) / (then - at) / 10, gpu, private, working)
    finally:
        run.wait(timeout=120)
        said = open(script + ".log", encoding="utf-8", errors="replace").read().splitlines()
        wrong = [line for line in said if "Ha fallado" in line]
        if wrong:
            print(name, wrong[0][:200])


def main():
    every = [{} for _ in sys.argv[1:]]
    for name in SCENES:
        threads = [threading.Thread(target=measures, args=(exe, which, name, every[which])) for which, exe in enumerate(sys.argv[1:])]
        [t.start() for t in threads]
        [t.join() for t in threads]
    for name in SCENES:
        print(name)
        for exe, results in zip(sys.argv[1:], every):
            cpu, gpu, private, working = results[name]
            print(f"   {os.path.basename(exe):18} processor {cpu:5.1f}% of one core   graphics {gpu:5.2f}%   memory {private:4.0f} MB ({working:.0f} in RAM)")
    if len(every) == 2:
        change = [100 * (every[1][n][0] / every[0][n][0] - 1) for n in SCENES if every[0][n][0] > 0]
        print(f"processor, median change over the scenes: {statistics.median(change):+.0f}%")


main()
