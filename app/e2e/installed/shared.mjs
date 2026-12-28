import { join } from "node:path";

export const OLD_VERSION = "0.0.1";
export const PORT = 47899;
export const SERVER = `http://127.0.0.1:${PORT}`;
export const target = join(import.meta.dirname, "../../../target");
/** The key and the server of the tests. */
export const work = join(target, "installed-test");
