// Claude Code checkpoints, scoped to one pi conversation in one runtime store.
import { createHash, randomUUID } from "node:crypto";
import {
    mkdirSync,
    readFileSync,
    renameSync,
    rmSync,
    writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import type { Folders } from "./claude.ts";

/** A Claude Code transcript kept for the next call of one pi conversation. */
export type Checkpoint = {
    id: string;
    model: string;
    instructions: string;
    history: string[];
    calls?: string[];
};

/** The checkpoint file of pi's conversation `session`. */
export function checkpointPath(at: Folders, session: string): string {
    const key = createHash("sha256").update(session).digest("hex");
    return join(at.config, "hamlet-sessions", `${key}.json`);
}

/** Takes the checkpoint before handing its transcript to a process that can change it. */
export function takeCheckpoint(path: string): Checkpoint | undefined {
    try {
        const text = readFileSync(path, "utf8");
        rmSync(path);
        const saved: Partial<Checkpoint> | null = JSON.parse(text);
        if (
            saved !== null &&
            typeof saved.id === "string" &&
            /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(saved.id) &&
            typeof saved.model === "string" &&
            typeof saved.instructions === "string" &&
            strings(saved.history) &&
            (saved.calls === undefined || strings(saved.calls))
        ) {
            return saved as Checkpoint;
        }
        process.stderr.write("claude session: invalid checkpoint\n");
    } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "ENOENT")
            process.stderr.write("claude session: checkpoint read failed\n");
    }
    return undefined;
}

/** Replaces the checkpoint at `path` with one rename, so a reader never sees part of one. */
export function saveCheckpoint(path: string, checkpoint: Checkpoint): boolean {
    const pending = `${path}.${randomUUID()}`;
    try {
        mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
        writeFileSync(pending, JSON.stringify(checkpoint), {
            flag: "wx",
            mode: 0o600,
        });
        renameSync(pending, path);
        return true;
    } catch {
        try {
            rmSync(pending, { force: true });
        } catch {}
        process.stderr.write("claude session: checkpoint write failed\n");
        return false;
    }
}

function strings(value: unknown): value is string[] {
    return (
        Array.isArray(value) && value.every((item) => typeof item === "string")
    );
}
