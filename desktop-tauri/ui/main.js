// Pairing window. Talks to the Rust side through Tauri commands and events only.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
let expiresAt = 0;

function setList(el, items, empty) {
  el.replaceChildren();
  if (items.length === 0) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = empty;
    el.append(li);
    return;
  }
  for (const text of items) {
    const li = document.createElement("li");
    li.textContent = text;
    el.append(li);
  }
}

async function refreshStatus() {
  const s = await invoke("status");
  $("desk").textContent = `${s.name} · port ${s.port}`;
  $("fp").textContent = s.fingerprint.match(/.{1,8}/g).slice(0, 4).join(" ") + " …";
  $("autopaste").checked = s.auto_paste;
  $("note").textContent = s.platform_note;
  setList(
    $("devices"),
    s.devices.map((d) => `${d.name} · paired ${new Date(d.paired_at_unix * 1000).toLocaleString()}`),
    "None yet",
  );
}

async function newCode() {
  const qr = await invoke("new_pairing_qr");
  $("qr").src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(qr.svg);
  $("addr").textContent = qr.hosts.length
    ? `Reachable at ${qr.hosts.join(", ")} on port ${qr.port}`
    : "No local network address found. Connect to Wi-Fi and press New code.";
  expiresAt = Date.now() + qr.expires_in_secs * 1000;
}

// Tells the user, before they scan, about the two things that silently stop a phone
// reaching this computer: Windows Firewall blocking the app, and a public network.
async function checkNetwork() {
  const n = await invoke("network_check").catch(() => null);
  const box = $("net");
  box.hidden = !n || (!n.firewall_blocked && n.category !== "Public");
  if (box.hidden) return;
  const where = n.network ? `this network (${n.network})` : "this network";
  $("allow-fw").hidden = !n.firewall_blocked;
  $("net-text").textContent = n.firewall_blocked
    ? `Windows Firewall is blocking the phone on ${where}, so pairing will time out. Press the button and accept Windows' prompt.`
    : `You are on a public network (${n.network || "unnamed"}). Hotel, hostel, café and guest Wi-Fi usually stop devices reaching each other. ` +
      "If the phone times out, turn on the phone's hotspot, connect this computer to it, and press New code.";
}

function tick() {
  const left = Math.max(0, Math.round((expiresAt - Date.now()) / 1000));
  $("countdown").textContent = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
  $("qr").classList.toggle("expired", left === 0);
}

const drops = [];
function addDrop(ev) {
  const phone = ev.phone_ms != null ? `phone ${ev.phone_ms} ms + ` : "";
  const where = ev.located ? ` at ${ev.located.x},${ev.located.y}` : ev.result === "pasted" ? " at the cursor" : "";
  const what = (ev.result === "pasted" ? "Pasted" : "Copied to clipboard") + where;
  drops.unshift(`${new Date().toLocaleTimeString()} · ${what} ${ev.width}×${ev.height} from ${ev.device_name} (${phone}desktop ${ev.desktop_ms} ms)`);
  drops.length = Math.min(drops.length, 8);
  setList($("drops"), drops, "Nothing received yet");
}

$("newcode").addEventListener("click", () => {
  newCode();
  checkNetwork();
});
$("allow-fw").addEventListener("click", async (e) => {
  e.target.disabled = true;
  try {
    await invoke("allow_firewall");
  } catch (err) {
    $("net-text").textContent = String(err);
  } finally {
    e.target.disabled = false;
  }
  await checkNetwork();
});
$("forget").addEventListener("click", async () => {
  await invoke("forget_devices");
  await refreshStatus();
});
$("autopaste").addEventListener("change", (e) => invoke("set_auto_paste", { on: e.target.checked }));

listen("bridge-event", async ({ payload }) => {
  if (payload.type === "paired") {
    await refreshStatus();
    await newCode(); // the shown code was just used
  } else if (payload.type === "dropped") {
    addDrop(payload);
  }
});
listen("settings-changed", refreshStatus);

refreshStatus();
newCode();
checkNetwork();
setInterval(tick, 1000);
