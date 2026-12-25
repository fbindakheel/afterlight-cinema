import { rpc } from "./lib/bridge";
import "./styles.css";
import { setLang } from "./lib/i18n";

// The language comes first: pages write their texts as they load, so nothing is ever shown in the wrong one.
const el = document.getElementById("root")!;
const saved = await rpc<{ settings: { ui: { lang?: string } } }>("settings.get").catch(() => null);
await setLang(saved?.settings.ui.lang);
(await import("./app")).start(el);
