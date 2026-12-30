/**
 * Connects a plugin, or one of its pages, to BakingCore.
 *
 * The same file works in Node.js and in a page. It has no dependency.
 */
const PROTOCOL = 1;
/** Error codes given by BakingCore, found in {@link BakingError.code}. */
export const ErrorCode = {
    InvalidRequest: -32600,
    UnknownMethod: -32601,
    InvalidParams: -32602,
    Internal: -32603,
    /** This page or plugin is not allowed to do this. */
    Forbidden: 1,
    /** The contract is not in the manifest, or has no such item. */
    UnknownItem: 2,
    /** Nobody provides it at the moment. */
    Unavailable: 3,
    /** The other plugin did not answer in time. */
    Timeout: 4,
    /** The value does not match the contract. */
    Contract: 5,
    /** The other plugin answered with an error. */
    Failed: 6,
    /** The game is not connected. */
    NoGame: 7,
    /** The user of the other PC does not let this one use the plugin. */
    RefusedThere: 8,
    /** The other PC does not have the plugin, or has too old a version. */
    MissingThere: 9,
};
export class BakingError extends Error {
    code;
    constructor(code, message) {
        super(message);
        this.code = code;
        this.name = "BakingError";
    }
}
const env = typeof process === "undefined" ? undefined : process.env;
const isProcess = env?.BAKING_URL !== undefined;
/**
 * Opens the connection. A plugin's process calls it once, sets itself up, then
 * calls {@link Baking.ready}.
 */
export async function connect() {
    if (isProcess) {
        return Baking.open(env?.BAKING_URL ?? "", env?.BAKING_TOKEN ?? "");
    }
    const token = new URLSearchParams(location.hash.slice(1)).get("token") ?? "";
    return Baking.open(`ws://${location.host}/api`, token);
}
export class Baking {
    /** Identifier of this plugin. */
    plugin;
    role;
    /** Version of BakingCore. */
    version;
    /** For a scene, which one of its variants this is, if it has any. */
    variant;
    #socket;
    #waiting;
    #subscriptions = new Map();
    #handlers = new Map();
    #stopping = [];
    constructor(socket, waiting, welcome) {
        this.#socket = socket;
        this.#waiting = waiting;
        this.plugin = welcome.plugin;
        this.role = welcome.role;
        this.version = welcome.version;
        this.variant = welcome.variant;
    }
    /** Prefer {@link connect}, which finds the address and the token. */
    static async open(url, token) {
        const socket = new WebSocket(url);
        const waiting = new Map();
        let baking;
        const welcome = await new Promise((resolve, reject) => {
            const lost = () => reject(new BakingError(ErrorCode.Unavailable, "BakingCore does not answer"));
            waiting.set(0, { resolve: (result) => resolve(result), reject });
            socket.onerror = lost;
            socket.onclose = () => (baking ? baking.#lost(url) : lost());
            socket.onopen = () => {
                const params = { token, protocol: PROTOCOL };
                socket.send(JSON.stringify({ jsonrpc: "2.0", id: 0, method: "hello", params }));
            };
            socket.onmessage = ({ data }) => {
                const packet = JSON.parse(String(data));
                if (packet.method !== undefined) {
                    if (baking) {
                        void baking.#receive(packet.method, packet);
                    }
                    return;
                }
                const call = waiting.get(packet.id);
                waiting.delete(packet.id);
                if (packet.error) {
                    call?.reject(new BakingError(packet.error.code, packet.error.message));
                }
                else {
                    call?.resolve(packet.result);
                }
            };
        });
        baking = new Baking(socket, waiting, welcome);
        return baking;
    }
    /**
     * Says that the plugin is set up. Until then, calls to its functions wait. A
     * process that does not call this is stopped after 20 seconds.
     */
    async ready() {
        await this.request("ready");
    }
    /**
     * Runs when the app asks the plugin to stop. The process ends once it is
     * done, and after three seconds in any case.
     */
    onStop(action) {
        this.#stopping.push(action);
    }
    game = {
        /** Receives the state of the game, starting with the current one. */
        onState: (listener, { source = "active", maxRate } = {}) => this.#subscribe("game.subscribe", { source, maxRate }, (method, params) => {
            if (method === "game.state") {
                listener(params.state, params.source);
            }
        }),
        /** Receives what happens: goals, saves, the end of the match... */
        onEvent: (listener, { source = "active" } = {}) => this.#subscribe("game.subscribe", { source, maxRate: 0 }, (method, params) => {
            if (method === "game.event") {
                listener(params.event, params.source);
            }
        }),
        /**
         * Receives the messages exactly as the game sent them. Only for the game of
         * this PC: other PCs do not send them.
         */
        onRaw: (listener, { source = "active" } = {}) => this.#subscribe("game.subscribe", { source, maxRate: 0, raw: true }, (method, params) => {
            if (method === "game.raw") {
                listener(params.event, params.data, params.source);
            }
        }),
        /**
         * Receives the list of followed games, at each change. There is one for each
         * PC. Give the `id` of one as the `source` of the other functions.
         */
        onSources: (listener) => this.#subscribe("sources.subscribe", {}, (_, params) => listener(params.sources)),
        /**
         * Sends a command to the game. The game gives no answer: success means that
         * the command was sent, not that it was obeyed.
         */
        send: async (command, source) => {
            await this.request("game.send", { command, source });
        },
        pause: () => this.game.send({ Command: "SetMatchPaused", Data: { bPaused: true } }),
        resume: () => this.game.send({ Command: "SetMatchPaused", Data: { bPaused: false } }),
        showHud: (visible) => this.game.send({ Command: "SetHUDVisibility", Data: { bVisible: visible } }),
        /** Follows the ball, or a player by their `shortcut`. */
        camera: (focus, view) => this.game.send({
            Command: "ChangePOV",
            Data: {
                ...(focus !== undefined && { Focus: focus === "ball" ? "Ball" : String(focus) }),
                ...(view !== undefined && { Perspective: view }),
            },
        }),
    };
    /** Publishes a value of a contract that this plugin provides. */
    async publish(item, value) {
        await this.request("data.publish", { item, value });
    }
    /** Receives a published value, starting with the last one if there is one. */
    watch(item, listener, options = {}) {
        return this.#subscribe("data.subscribe", { item, for: options.for }, (_, params) => listener(params.value));
    }
    /**
     * Suggests other PCs to pair with, for instance those of a VPN, in place of
     * the previous ones. The user still chooses one and types its code. Only for
     * the plugin's process.
     */
    async suggestPcs(pcs) {
        await this.request("pcs.suggest", { pcs });
    }
    /** Calls a function of another plugin. */
    async call(item, input, options = {}) {
        const { timeoutMs, for: plugin, source } = options;
        const params = { item, input, timeoutMs, for: plugin, source };
        return (await this.request("functions.call", params));
    }
    /**
     * Asks the user of the PC of a game to install this plugin there, or its newer
     * version, and to let this PC use it. Ends once they can see it, before they
     * choose. Fails with `ErrorCode.RefusedThere` if they already refused.
     */
    async propose(source) {
        await this.request("pcs.propose", { source });
    }
    /** Answers calls to a function of a contract that this plugin provides. */
    handle(item, handler) {
        this.#handlers.set(item, handler);
    }
    /** Receives the entries that plugins added to a place, at each change. */
    extensions(point, listener) {
        return this.#subscribe("extensions.subscribe", { point }, (_, params) => listener(params.entries));
    }
    /** The shortcuts of `baking.json`, which work whichever window is in front. */
    shortcuts = {
        onPress: (name, action) => this.#subscribe("shortcuts.subscribe", {}, (method, params) => {
            if (method === "shortcuts.pressed") {
                if (params.shortcut === name)
                    action();
            }
            else if (!params.shortcuts.some((shortcut) => shortcut.name === name)) {
                this.log.error(`baking.json has no shortcut "${name}"`);
            }
        }),
        /** Receives all of them, at the start and when the user changes their keys. */
        watch: (listener) => this.#subscribe("shortcuts.subscribe", {}, (method, params) => {
            if (method === "shortcuts.changed")
                listener(params.shortcuts);
        }),
    };
    /** The pages of this plugin. */
    pages = {
        /**
         * Shows one of its panels, if the user is looking at the app or at the menu
         * above the game. Meant for what they just asked, maybe from the page of
         * another plugin that called this one.
         */
        open: async (page) => {
            await this.request("pages.open", { page });
        },
        /**
         * Replaces the list of scenes that the user made from a page. The app keeps
         * it and offers each one for OBS. Those that stay in the list keep their
         * address, and those that leave it are closed.
         *
         * `remove` names a function that this plugin provides, such as
         * `you.scenes@1/remove`. The user can then delete a scene from the app, which
         * calls it with `{ id }`.
         */
        setVariants: async (page, variants, { remove } = {}) => {
            await this.request("pages.setVariants", { page, variants, remove });
        },
        /** The full address, to open in OBS or in an `iframe`. It stays the same. */
        address: async (page, variant) => (await this.request("pages.address", { page, variant })),
        /** Gives a new address and closes the old one, in case it was seen on stream. */
        renewAddress: async (page, variant) => (await this.request("pages.renewAddress", { page, variant })),
    };
    /** Values kept for this plugin between two launches. */
    storage = {
        /** Gives `null` when there is nothing. */
        get: async (key) => (await this.request("storage.get", { key })),
        set: async (key, value) => {
            await this.request("storage.set", { key, value });
        },
        delete: async (key) => (await this.request("storage.delete", { key })),
        keys: async (prefix = "") => (await this.request("storage.keys", { prefix })),
    };
    /**
     * Texts that only this plugin can read, such as the key of an account. Only for
     * its process. Rejects with the code 3 when the system keeps no secrets.
     */
    secrets = {
        /** Gives `null` when there is nothing, or when the files come from another PC. */
        get: async (key) => (await this.request("secrets.get", { key })),
        set: async (key, value) => {
            await this.request("secrets.set", { key, value });
        },
        delete: async (key) => (await this.request("secrets.delete", { key })),
    };
    /** Writes to the app's log. */
    log = {
        debug: (message) => this.#log("debug", message),
        info: (message) => this.#log("info", message),
        warn: (message) => this.#log("warn", message),
        error: (message) => this.#log("error", message),
    };
    /** Calls a method of the protocol, for what has no function here. */
    request(method, params = {}) {
        return new Promise((resolve, reject) => this.#request(method, params, { resolve, reject }));
    }
    #nextId = 1;
    #request(method, params, waiting) {
        const id = this.#nextId++;
        this.#waiting.set(id, waiting);
        this.#send({ id, method, params });
    }
    #send(packet) {
        this.#socket.send(JSON.stringify({ jsonrpc: "2.0", ...packet }));
    }
    #log(level, message) {
        this.#send({ method: "log", params: { level, message } });
    }
    #subscribe(method, params, listener) {
        let stopped = false;
        let subscription;
        const end = () => {
            if (subscription !== undefined) {
                this.#subscriptions.delete(subscription);
                this.#send({ method: "unsubscribe", params: { subscription } });
            }
        };
        // Not a promise: several messages can be read in a row, and the first update
        // would then come before the promise is settled.
        this.#request(method, params, {
            resolve: (result) => {
                subscription = result.subscription;
                if (stopped) {
                    end();
                }
                else {
                    this.#subscriptions.set(subscription, listener);
                }
            },
            reject: (error) => {
                console.error(error);
                this.log.error(`${method}: ${error.message}`);
            },
        });
        return () => {
            if (!stopped) {
                stopped = true;
                end();
            }
        };
    }
    async #receive(method, { id, params = {} }) {
        if (method === "functions.invoke") {
            const answer = await this.#invoke(params);
            this.#send({ id, ...answer });
        }
        else if (method === "stop") {
            await this.#stop();
        }
        else if (method === "reload" && !isProcess) {
            location.reload();
        }
        else {
            this.#subscriptions.get(params.subscription)?.(method, params);
        }
    }
    async #invoke(params) {
        const handler = this.#handlers.get(params.item);
        if (!handler) {
            const message = `${this.plugin} has no handler for ${String(params.item)}`;
            return { error: { code: ErrorCode.UnknownMethod, message } };
        }
        try {
            const result = await handler(params.input, params.caller);
            return { result: result ?? null };
        }
        catch (error) {
            const message = error instanceof Error ? error.message : String(error);
            this.log.error(`${String(params.item)}: ${message}`);
            return { error: { code: ErrorCode.Internal, message } };
        }
    }
    async #stop() {
        for (const action of this.#stopping) {
            try {
                await action();
            }
            catch (error) {
                console.error(error);
            }
        }
        if (isProcess) {
            process?.exit(0);
        }
    }
    #lost(url) {
        for (const call of this.#waiting.values()) {
            call.reject(new BakingError(ErrorCode.Unavailable, "BakingCore is gone"));
        }
        this.#waiting.clear();
        if (isProcess) {
            // The app closed without a word: no reason to outlive it.
            void this.#stop();
        }
        else {
            reloadWhenBack(url);
        }
    }
}
/** Loads the page again once the app is back, so that OBS needs no help. */
function reloadWhenBack(url) {
    const retry = () => void setTimeout(() => reloadWhenBack(url), 2000);
    const socket = new WebSocket(url);
    socket.onopen = () => {
        socket.onclose = null;
        socket.close();
        location.reload();
    };
    socket.onclose = retry;
}
