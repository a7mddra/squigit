let ring = null;

function place(window) {
  if (!String(window.resourceClass).toLowerCase().includes("squigit")) return;
  const frame = window.frameGeometry;
  if (window.caption === "Squigit Wheel") {
    const pointer = workspace.cursorPos;
    const output = workspace.screenAt(pointer);
    const area = workspace.clientArea(
      KWin.WorkArea,
      output,
      workspace.currentDesktop,
    );
    const x = Math.round(
      Math.max(
        area.x,
        Math.min(
          pointer.x - frame.width / 2,
          area.x + area.width - frame.width,
        ),
      ),
    );
    const y = Math.round(
      Math.max(
        area.y,
        Math.min(
          pointer.y - frame.height / 2,
          area.y + area.height - frame.height,
        ),
      ),
    );
    frame.x = x;
    frame.y = y;
    window.frameGeometry = frame;
    ring = window;
    workspace.activeWindow = window;
  } else if (window.caption === "Squigit Wheel Label" && ring) {
    const parent = ring.frameGeometry;
    frame.x = Math.round(parent.x + (parent.width - frame.width) / 2);
    frame.y = Math.round(parent.y + (parent.height - frame.height) / 2);
    window.frameGeometry = frame;
  }
}

workspace.windowAdded.connect(place);
workspace.windowRemoved.connect((window) => {
  if (ring === window) ring = null;
});
