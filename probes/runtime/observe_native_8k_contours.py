"""Wait for a user-launched SimCity and observe the first draw per contour bind.

Run before game startup. Pass an output JSONL path under project tmp/. No spawn,
installation changes, rendering overrides or save access. Ctrl+C detaches.
"""
import argparse
import json
from pathlib import Path
import threading
import time

import frida


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--pid", type=int)
    args = parser.parse_args()
    path = args.output.resolve()
    if not path.is_relative_to((Path.cwd() / "tmp").resolve()):
        parser.error("Run from project root and write under tmp/")
    source = Path(__file__).with_suffix(".cjs").read_text(encoding="utf-8")
    device = frida.get_local_device()
    done = threading.Event()
    with path.open("x", encoding="utf-8") as stream:
        def record(event):
            print(json.dumps(event), file=stream, flush=True)

        record({"event": "waiting"})
        while True:
            try:
                session = device.attach(args.pid or "SimCity.exe")
                break
            except frida.ProcessNotFoundError:
                if args.pid:
                    raise
                time.sleep(0.25)
        session.on("detached", lambda *_: done.set())
        try:
            guard = "if (Process.mainModule.name.toLowerCase() !== 'simcity.exe') throw Error('Wrong process');\n"
            script = session.create_script(guard + source)
            script.on("message", lambda msg, _: record(msg.get("payload", msg)))
            script.load()
            record({"event": "attached"})
            while not done.wait(1):
                pass
        finally:
            session.detach()
            record({"event": "detached"})


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        pass
