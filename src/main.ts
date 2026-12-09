import { mount } from "svelte";
import App from "./app/App.svelte";
import "./styles/tokens.css";
import "./styles/base.css";

const target = document.getElementById("app");
if (!target) {
  throw new Error("Application root element #app is missing");
}

const app = mount(App, { target });

export default app;
