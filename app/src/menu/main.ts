import "../lib/fonts";
import "../app.css";
import { mount } from "svelte";
import Menu from "./Menu.svelte";

const target = document.getElementById("app");
if (target) mount(Menu, { target });
