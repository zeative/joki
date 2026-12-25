// Every page tells the judge how it looks now.
const tell = (state) => fetch("/state" + location.pathname.replace(".html", ""), { method: "POST", body: JSON.stringify(state) });
