"""A stand-in "target app" for the Linux end-to-end test.

Opens a full-screen window. When it receives the paste shortcut (Ctrl+V), it reads
the image/png the bridge put on the clipboard, saves it to the path given as the
first argument, and exits. Exits with status 1 after 30 seconds if nothing arrives.
"""
import subprocess
import sys
import tkinter as tk

out = sys.argv[1]
root = tk.Tk()
root.geometry(f"{root.winfo_screenwidth()}x{root.winfo_screenheight()}+0+0")
root.title("paste target")


def on_paste(_event=None):
    png = subprocess.run(
        ["xclip", "-selection", "clipboard", "-t", "image/png", "-o"],
        capture_output=True, timeout=5, check=True,
    ).stdout
    with open(out, "wb") as f:
        f.write(png)
    print(f"pasted {len(png)} bytes", flush=True)
    root.destroy()


def give_up():
    print("no paste received", flush=True)
    root.destroy()
    sys.exit(1)


root.bind_all("<Control-v>", on_paste)
root.after(30000, give_up)
root.after(200, lambda: (root.focus_force(), print("ready", flush=True)))
root.mainloop()
