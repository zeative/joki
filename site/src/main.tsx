import "@fontsource-variable/gabarito";
import { StrictMode } from "react";
import { createRoot, hydrateRoot } from "react-dom/client";
import "../../src/style.css";
import { Missing } from "./Missing";
import { Page } from "./Page";
import "./site.css";

const root = document.getElementById("root")!;
// The page that was built knows itself. In development every address has to be recognised.
const View = root.querySelector(".missing") || location.pathname.startsWith("/404") ? Missing : Page;
const view = <StrictMode><View /></StrictMode>;
if (root.firstElementChild) hydrateRoot(root, view);
else createRoot(root).render(view);
