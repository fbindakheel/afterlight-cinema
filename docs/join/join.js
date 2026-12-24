// Turns the part after # into a button. Anything that isn't an invitation is refused.
const code = location.hash.slice(1);
if (/^[A-Za-z0-9_-]{20,3000}$/.test(code)) {
  const a = document.getElementById("go");
  a.href = `afterlight://join/${code}`;
  a.hidden = false;
} else {
  document.getElementById("title").textContent = "This invitation isn't complete";
  document.getElementById("text").textContent = "Copy the whole link, or ask your friend for a new one.";
}
