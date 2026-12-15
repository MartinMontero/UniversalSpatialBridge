"""A stand-in "target app" for the Linux end-to-end test.

Opens a full-screen window. When it receives the paste shortcut (Ctrl+V), it reads
the image/png the bridge put on the clipboard, saves it to the path given as the
first argument, and exits. Exits with status 1 after 30 seconds if nothing arrives.
If a mouse click came before the paste, its screen position is written to the path
given as the optional second argument, as "X Y".
"""
import subprocess
import sys
import tkinter as tk

out = sys.argv[1]
click_out = sys.argv[2] if len(sys.argv) > 2 else None
last_click = None
root = tk.Tk()
root.geometry(f"{root.winfo_screenwidth()}x{root.winfo_screenheight()}+0+0")
root.title("paste target")

# Fill the window with lines of text, like a document, so the desktop can find the
# phone's view of the screen by image matching.
canvas = tk.Canvas(root, bg="white", highlightthickness=0)
canvas.pack(fill="both", expand=True)
words = ("bridge paste screen phone camera cutout object window desktop match point "
         "frame marker image clipboard network pixel corner layout").split()
y, n = 30, 0
while y < root.winfo_screenheight():
    line = " ".join(words[(n * 7 + k * 3) % len(words)] for k in range(14 + n % 5))
    canvas.create_text(40 + (n % 4) * 25, y, text=line, anchor="w", font=("Helvetica", 14 + n % 3 * 2))
    y += 34
    n += 1


def on_click(event):
    global last_click
    last_click = (event.x_root, event.y_root)
    print(f"click at {last_click}", flush=True)


def on_paste(_event=None):
    png = subprocess.run(
        ["xclip", "-selection", "clipboard", "-t", "image/png", "-o"],
        capture_output=True, timeout=5, check=True,
    ).stdout
    with open(out, "wb") as f:
        f.write(png)
    if click_out and last_click:
        with open(click_out, "w") as f:
            f.write(f"{last_click[0]} {last_click[1]}\n")
    print(f"pasted {len(png)} bytes", flush=True)
    root.destroy()


def give_up():
    print("no paste received", flush=True)
    root.destroy()
    sys.exit(1)


root.bind_all("<Control-v>", on_paste)
root.bind_all("<Button-1>", on_click)
root.after(int(sys.argv[3]) * 1000 if len(sys.argv) > 3 else 30000, give_up)
root.after(200, lambda: (root.focus_force(), print("ready", flush=True)))
root.mainloop()
