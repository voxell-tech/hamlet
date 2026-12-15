import { spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { afterEach, expect, test } from "vitest";
import { PROTOCOL_VERSION } from "../src/protocol.ts";

const MAIN = join(import.meta.dirname, "..", "src", "main.ts");
const folders: string[] = [];
const closers: (() => void)[] = [];

afterEach(() => {
    for (const close of closers.splice(0)) close();
    for (const folder of folders.splice(0))
        rmSync(folder, { recursive: true, force: true });
});

type Heard = Record<string, unknown>;

/** A runtime in a conversation whose first model call waits for `release`, with the server's other answers given, as the test is the server. */
async function serve() {
    const folder = mkdtempSync(join(tmpdir(), "hamlet-pi-withdraw-"));
    folders.push(folder);
    const faux = join(folder, "faux.json");
    writeFileSync(faux, JSON.stringify({ agents: { "0": ["one", "two"] } }));
    const child = spawn(
        process.execPath,
        [
            "--disable-warning=ExperimentalWarning",
            MAIN,
            ...["--runtime", "pi-test", "--store", join(folder, "pi.sqlite")],
            ...["--transport", "stdio", "--fresh", "--faux", faux],
        ],
        { stdio: ["pipe", "pipe", "inherit"] },
    );
    closers.push(() => child.kill("SIGKILL"));
    let sent = 0;
    const send = (message: Record<string, unknown>): string => {
        sent += 1;
        const id = `s${sent}`;
        child.stdin.write(
            `${JSON.stringify({ v: PROTOCOL_VERSION, id, ...message })}\n`,
        );
        return id;
    };
    const heard: Heard[] = [];
    const waiters: (() => void)[] = [];
    let held: string | undefined;
    const reading = (async () => {
        for await (const line of createInterface({ input: child.stdout })) {
            const message = JSON.parse(line) as Heard;
            heard.push(message);
            const re = message.id;
            switch (message.type) {
                case "hello":
                    send({ type: "welcome", re, tools: [], windows: {} });
                    send({
                        type: "create",
                        key: "b1",
                        agent: 0,
                        kind: "chat",
                        model: { provider: "faux", id: "faux-1" },
                    });
                    break;
                case "attempt":
                    // The turn waits here until the test lets it go.
                    held = String(re);
                    break;
                case "usage":
                    send({ type: "charged", re });
                    break;
                case "scrub":
                    send({ type: "scrubbed", re, value: message.value });
                    break;
                case "prompt":
                    send({ type: "sections", re, sections: [] });
                    break;
                case "yield":
                    send({ type: "verdict", re });
                    break;
                case "allow":
                    send({ type: "allowed", re });
                    break;
            }
            for (const wake of waiters.splice(0)) wake();
        }
    })();
    /** The first message not yet taken that `match` accepts. */
    const taken = new Set<Heard>();
    const next = async (match: (m: Heard) => boolean): Promise<Heard> => {
        for (;;) {
            const found = heard.find((m) => !taken.has(m) && match(m));
            if (found !== undefined) {
                taken.add(found);
                return found;
            }
            await Promise.race([
                new Promise<void>((resolve) => waiters.push(resolve)),
                reading.then(() => {
                    throw new Error("the runtime ended");
                }),
            ]);
        }
    };
    const ofType = (type: string, re?: string) => (m: Heard) =>
        m.type === type && (re === undefined || m.re === re);
    const release = () => {
        if (held === undefined) throw new Error("no model call is waiting");
        send({
            type: "allowance",
            re: held,
            selection: {
                model: { provider: "faux", id: "faux-1" },
                price: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 },
            },
        });
        held = undefined;
    };
    const created = await next(ofType("created"));
    const conversation = String(created.conversation);
    const submit = async (request: string, steer: boolean) => {
        const re = send({
            type: "submit",
            conversation,
            request,
            content: request,
            images: [],
            steer,
        });
        return await next(ofType("admitted", re));
    };
    const withdraw = async (submission: unknown) => {
        const re = send({
            type: "withdraw",
            conversation,
            submission: String(submission),
        });
        return await next(ofType("withdrawn", re));
    };
    return { heard, next, ofType, release, submit, withdraw, held: () => held };
}

test("a steer the runtime holds is taken back before its conversation reads it, and its end is told by the answer alone", async () => {
    const server = await serve();
    const first = await server.submit("r1", false);
    // The first line's turn waits for its model.
    await until(() => server.held() !== undefined);
    const steer = await server.submit("r2", true);
    expect(steer.status).toBe("queued");
    const answer = await server.withdraw(steer.submission);
    expect(answer.how).toBe("withdrawn");
    server.release();
    await server.next(
        (m) =>
            m.type === "settled" && m.request === "r1" && m.status === "done",
    );
    expect(
        server.heard.filter((m) => m.type === "settled" && m.request === "r2"),
    ).toEqual([]);
    expect(
        server.heard.filter(
            (m) =>
                m.type === "kept" &&
                (m.item as Heard | undefined)?.request === "r2",
        ),
    ).toEqual([]);
    // The line that began the turn was placed already, and later it has ended.
    expect((await server.withdraw(first.submission)).how).toBe("ended");
});

test("a line its conversation placed already stays, and its withdrawal is refused", async () => {
    const server = await serve();
    const first = await server.submit("r1", false);
    await until(() => server.held() !== undefined);
    expect(first.status).toBe("placed");
    expect((await server.withdraw(first.submission)).how).toBe("placed");
    server.release();
    await server.next(
        (m) =>
            m.type === "settled" && m.request === "r1" && m.status === "done",
    );
    expect((await server.withdraw("99999")).how).toBe("unknown");
});

/** Waits until `holds`. */
async function until(holds: () => boolean): Promise<void> {
    for (let tries = 0; tries < 400 && !holds(); tries++)
        await new Promise((resolve) => setTimeout(resolve, 25));
    if (!holds()) throw new Error("the condition never held");
}
