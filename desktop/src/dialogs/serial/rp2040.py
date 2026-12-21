"""Process adapter for the optional NODALAB RP2040 backend. Never import Qt."""
import importlib.metadata
import json
import sys


def main():
    folder = sys.argv[1]
    sys.path.insert(0, folder)
    providers = [ep for dist in importlib.metadata.distributions(path=[folder])
                 for ep in dist.entry_points
                 if ep.group == "nodalab.backends" and ep.name == "rp2040"]
    if len(providers) != 1:
        raise ValueError("Install one NODALAB RP2040 backend in Settings")
    backend = providers[0].load()()
    runtime = backend.create_runtime()
    runner = backend.create_micropython_runner(runtime)
    runner.start(json.loads(sys.stdin.readline()), "<firmware>")
    active = set()
    try:
        for line in sys.stdin:
            request = json.loads(line)
            state = runtime.snapshot()
            levels = request["inputs"]
            for pin in active | levels.keys():
                mode = state["modes"].get(pin)
                if mode and mode != "OUTPUT":
                    runtime.set_input(int(pin), int(levels.get(pin, mode == "INPUT_PULLUP")))
            active = set(levels)
            for data in request["rx"]:
                if runner.running and not runner.serial_send(0, bytes(data)):
                    raise BufferError("Serial queue full")
            done = not runner.running
            state = runtime.snapshot()
            print(json.dumps(dict(done=done, error=str(runner.error or "")[:512],
                                  tx=list(runner.serial_read(0)[-8192:]),
                                  gpio=state["gpio"], modes=state["modes"])), flush=True)
            if done:
                return
    finally:
        runner.stop()


try:
    main()
except Exception as exc:
    print(json.dumps({"error": str(exc)[:512]}), flush=True)
