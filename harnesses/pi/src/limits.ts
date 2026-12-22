// The limits a provider keeps on a plan or key: read when the server asks, and seen as turns run.
import { getIdentityHeaders } from "@earendil-works/pi-ai/utils/identity";
import type { Limits, LimitWindow } from "./protocol.ts";

/** Records what a turn learnt of `provider`'s limits. */
type Listener = (provider: string, limits: Limits) => void;

const listeners = new Set<Listener>();

/** Calls `listener` with what each turn learns of a provider's limits, until the returned function is called. */
export function onSeen(listener: Listener): () => void {
    listeners.add(listener);
    return () => listeners.delete(listener);
}

/** Tells the listeners what a turn learnt of `provider`'s limits. */
export function seen(provider: string, limits: Limits): void {
    for (const listener of listeners) listener(provider, limits);
}

/** What a ChatGPT answer refused for a limit of the plan says: Codex's code, or pi's words for it. */
export const CHATGPT_REFUSAL =
    /usage_limit_reached|hit your ChatGPT usage limit/i;

/**
 * What a ChatGPT refusal tells: that the plan refused. Which limit, and when it lifts, come from the read of the usage
 * that follows it.
 */
export function chatgptRefused(now = Date.now()): Limits {
    return { checked: now, state: "refused", windows: [] };
}

/** Where ChatGPT tells a plan's use, the address Codex reads it from. */
export const CHATGPT_USAGE = "https://chatgpt.com/backend-api/wham/usage";

/** A ChatGPT window as its usage answer returns it. */
type ChatgptWindow = {
    used_percent?: number | null;
    limit_window_seconds?: number | null;
    reset_after_seconds?: number | null;
    /** Seconds since the epoch. */
    reset_at?: number | null;
} | null;

type ChatgptRateLimit = {
    allowed?: boolean;
    limit_reached?: boolean;
    primary_window?: ChatgptWindow;
    secondary_window?: ChatgptWindow;
} | null;

/** The part of ChatGPT's usage answer the limits are read from. */
export type ChatgptUsage = {
    plan_type?: string | null;
    rate_limit?: ChatgptRateLimit;
    additional_rate_limits?:
        | {
              limit_name?: string | null;
              metered_feature?: string | null;
              rate_limit?: ChatgptRateLimit;
          }[]
        | null;
};

/** A ChatGPT plan's limits from its usage answer. */
export function chatgptUsage(usage: ChatgptUsage, now = Date.now()): Limits {
    const plan = planName(usage.plan_type);
    const windows: LimitWindow[] = [];
    let reached = false;
    const add = (prefix: string, under: string, limit?: ChatgptRateLimit) => {
        if (limit == null) return;
        reached ||= limit.limit_reached === true || limit.allowed === false;
        for (const [id, window] of [
            ["primary", limit.primary_window],
            ["secondary", limit.secondary_window],
        ] as const)
            if (window != null)
                windows.push(
                    chatgptWindow(`${prefix}${id}`, under, window, now),
                );
    };
    add("", "", usage.rate_limit);
    for (const extra of usage.additional_rate_limits ?? []) {
        const name = extra.limit_name ?? extra.metered_feature;
        if (name == null || name === "") continue;
        add(
            `${extra.metered_feature ?? name}:`,
            ` · ${name}`,
            extra.rate_limit,
        );
    }
    return {
        checked: now,
        ...(plan === undefined ? {} : { plan }),
        state:
            reached || windows.some((w) => (w.used ?? 0) >= 100)
                ? "refused"
                : "ok",
        windows,
    };
}

function chatgptWindow(
    id: string,
    under: string,
    window: NonNullable<ChatgptWindow>,
    now: number,
): LimitWindow {
    const seconds = window.limit_window_seconds ?? undefined;
    const length =
        seconds === undefined || !(seconds > 0)
            ? undefined
            : Math.round(seconds / 60);
    const resets =
        window.reset_at != null
            ? window.reset_at * 1000
            : window.reset_after_seconds != null
              ? now + window.reset_after_seconds * 1000
              : undefined;
    // A window that reset since tells nothing of its use now.
    const passed = resets !== undefined && resets <= now;
    return {
        id,
        name: `${lengthName(length)}${under}`,
        ...(length === undefined ? {} : { length }),
        ...(window.used_percent == null || passed
            ? {}
            : { used: percent(window.used_percent) }),
        ...(resets !== undefined && resets > now ? { resets } : {}),
    };
}

/** A window's name by its length in minutes, as Claude's are named. */
function lengthName(length: number | undefined): string {
    if (length === undefined) return "Limit";
    if (length <= 300) return "Session";
    if (length === 1_440) return "Daily";
    if (length === 10_080) return "Weekly";
    if (length >= 40_000 && length <= 45_000) return "Monthly";
    return length % 1_440 === 0
        ? `${length / 1_440}-day`
        : `${Math.round(length / 60)}-hour`;
}

/** A plan's name as a provider tells it, "plus" as "Plus". */
function planName(plan: string | null | undefined): string | undefined {
    if (plan == null || plan === "") return undefined;
    return plan.charAt(0).toUpperCase() + plan.slice(1);
}

/** The ChatGPT account a ChatGPT access token is for. */
function chatgptAccount(token: string): string | undefined {
    const [, payload] = token.split(".");
    if (payload === undefined) return undefined;
    try {
        const claims = JSON.parse(
            Buffer.from(payload, "base64url").toString("utf8"),
        ) as Record<string, { chatgpt_account_id?: unknown } | undefined>;
        const account =
            claims["https://api.openai.com/auth"]?.chatgpt_account_id;
        return typeof account === "string" ? account : undefined;
    } catch {
        return undefined;
    }
}

/** A ChatGPT plan's limits, read with its access token the way Codex reads them. */
export async function chatgptLimits(
    token: string,
    signal: AbortSignal,
    now = Date.now(),
    address = CHATGPT_USAGE,
): Promise<Limits> {
    const account = chatgptAccount(token);
    const response = await fetch(address, {
        headers: {
            Authorization: `Bearer ${token}`,
            ...(account === undefined ? {} : { "chatgpt-account-id": account }),
            originator: "pi",
            ...getIdentityHeaders({ provider: "chatgpt", baseUrl: address }),
        },
        signal,
    });
    if (!response.ok)
        throw new Error(
            `HTTP ${response.status}: ${(await response.text()).slice(0, 200)}`,
        );
    return chatgptUsage((await response.json()) as ChatgptUsage, now);
}

/**
 * What a ChatGPT reply's headers tell of the plan's windows, as Codex reads them: `x-codex-primary-used-percent`,
 * `-window-minutes` and `-reset-at` (or `-reset-after-seconds`), and the same for `secondary`. None where they tell
 * nothing.
 */
export function chatgptHeaders(
    headers: Record<string, string>,
    now = Date.now(),
): Limits | undefined {
    const read = (name: string) => {
        const value = Number(headers[`x-codex-${name}`]);
        return headers[`x-codex-${name}`] === undefined ||
            !Number.isFinite(value)
            ? undefined
            : value;
    };
    const windows: LimitWindow[] = [];
    for (const id of ["primary", "secondary"]) {
        const used = read(`${id}-used-percent`);
        if (used === undefined) continue;
        const minutes = read(`${id}-window-minutes`);
        const at = read(`${id}-reset-at`);
        const after = read(`${id}-reset-after-seconds`);
        windows.push(
            chatgptWindow(
                id,
                "",
                {
                    used_percent: used,
                    limit_window_seconds:
                        minutes === undefined ? null : minutes * 60,
                    reset_at: at ?? null,
                    reset_after_seconds: after ?? null,
                },
                now,
            ),
        );
    }
    if (windows.length === 0) return undefined;
    return {
        checked: now,
        state: windows.some((w) => (w.used ?? 0) >= 100) ? "refused" : "ok",
        windows,
    };
}

/** The limits of a provider that tells nothing of them. */
export function unknown(now = Date.now()): Limits {
    return { checked: now, state: "unknown", windows: [] };
}

/** Claude's windows of time: their names and lengths in minutes. */
const CLAUDE_WINDOWS: Record<string, { name: string; length: number }> = {
    five_hour: { name: "Session", length: 300 },
    seven_day: { name: "Weekly", length: 10_080 },
    seven_day_opus: { name: "Weekly · Opus", length: 10_080 },
    seven_day_sonnet: { name: "Weekly · Sonnet", length: 10_080 },
};

/** A Claude window as Claude's `/usage` returns it: use in percent and an ISO reset. */
type ClaudeWindow = {
    utilization: number | null;
    resets_at: string | null;
} | null;

/** The part of the Agent SDK's usage answer the limits are read from. */
export type ClaudeUsage = {
    subscription_type: string | null;
    rate_limits_available: boolean;
    rate_limits: {
        five_hour?: ClaudeWindow;
        seven_day?: ClaudeWindow;
        seven_day_opus?: ClaudeWindow;
        seven_day_sonnet?: ClaudeWindow;
        model_scoped?: {
            display_name: string;
            utilization: number | null;
            resets_at: string | null;
        }[];
    } | null;
};

/** The Claude plan's limits from the Agent SDK's usage answer. */
export function claudeUsage(usage: ClaudeUsage, now = Date.now()): Limits {
    const plan = planName(usage.subscription_type);
    const limits = usage.rate_limits;
    if (!usage.rate_limits_available || limits === null)
        return { ...unknown(now), ...(plan === undefined ? {} : { plan }) };
    const windows: LimitWindow[] = [];
    const add = (id: string, window: ClaudeWindow | undefined) => {
        const known = CLAUDE_WINDOWS[id];
        if (window == null || known === undefined) return;
        windows.push(claudeWindow(id, known.name, known.length, window, now));
    };
    add("five_hour", limits.five_hour);
    add("seven_day", limits.seven_day);
    // The weekly windows of each model, in the newer list where it is there.
    if (limits.model_scoped === undefined) {
        add("seven_day_opus", limits.seven_day_opus);
        add("seven_day_sonnet", limits.seven_day_sonnet);
    } else
        for (const model of limits.model_scoped)
            windows.push(
                claudeWindow(
                    `model:${model.display_name}`,
                    `Weekly · ${model.display_name}`,
                    10_080,
                    model,
                    now,
                ),
            );
    return {
        checked: now,
        ...(plan === undefined ? {} : { plan }),
        state: windows.some((w) => (w.used ?? 0) >= 100) ? "refused" : "ok",
        windows,
    };
}

function claudeWindow(
    id: string,
    name: string,
    length: number,
    window: NonNullable<ClaudeWindow>,
    now: number,
): LimitWindow {
    const resets =
        window.resets_at === null ? Number.NaN : Date.parse(window.resets_at);
    // A window that reset since tells nothing of its use now.
    const passed = Number.isFinite(resets) && resets <= now;
    return {
        id,
        name,
        length,
        ...(window.utilization === null || passed
            ? {}
            : { used: percent(window.utilization) }),
        ...(Number.isFinite(resets) && resets > now ? { resets } : {}),
    };
}

/** What the Claude program says of a limit as a turn runs, a `rate_limit_event`'s info. */
export type ClaudeRateLimit = {
    status: "allowed" | "allowed_warning" | "rejected";
    /** Seconds since the epoch. */
    resetsAt?: number;
    rateLimitType?: string;
    /** From 0 to 1. */
    utilization?: number;
};

/** What a turn learnt from a `rate_limit_event`: the state, and the window it names where it names one. */
export function claudeEvent(info: ClaudeRateLimit, now = Date.now()): Limits {
    const known =
        info.rateLimitType === undefined
            ? undefined
            : CLAUDE_WINDOWS[info.rateLimitType];
    const windows: LimitWindow[] =
        known === undefined || info.rateLimitType === undefined
            ? []
            : [
                  {
                      id: info.rateLimitType,
                      name: known.name,
                      length: known.length,
                      ...(info.utilization === undefined
                          ? info.status === "rejected"
                              ? { used: 100 }
                              : {}
                          : { used: percent(info.utilization * 100) }),
                      ...(info.resetsAt === undefined
                          ? {}
                          : { resets: info.resetsAt * 1000 }),
                  },
              ];
    return {
        checked: now,
        state:
            info.status === "rejected"
                ? "refused"
                : info.status === "allowed_warning"
                  ? "warning"
                  : "ok",
        windows,
    };
}

/** OpenRouter's key caps and how often each resets. */
const OPENROUTER_RESETS: Record<string, { name: string; length?: number }> = {
    daily: { name: "Daily cap", length: 1_440 },
    weekly: { name: "Weekly cap", length: 10_080 },
    monthly: { name: "Monthly cap" },
};

/**
 * An OpenRouter key's cap, from its documented `GET /key`. A key with no cap has no window and is never refused for
 * one.
 */
export async function openrouterLimits(
    key: string,
    baseUrl: string,
    signal: AbortSignal,
    now = Date.now(),
): Promise<Limits> {
    const response = await fetch(`${baseUrl.replace(/\/+$/, "")}/key`, {
        headers: { Authorization: `Bearer ${key}` },
        signal,
    });
    if (!response.ok)
        throw new Error(
            `HTTP ${response.status}: ${(await response.text()).slice(0, 200)}`,
        );
    const body = (await response.json()) as {
        data?: {
            limit?: number | null;
            limit_remaining?: number | null;
            limit_reset?: string | null;
        };
    };
    const data = body.data ?? {};
    const cap = data.limit;
    // No cap is `null`; a cap of nothing is spent from the start.
    if (typeof cap !== "number" || !(cap >= 0))
        return { checked: now, state: "ok", windows: [] };
    const left = Math.max(0, Math.min(cap, data.limit_remaining ?? cap));
    const reset =
        data.limit_reset == null
            ? undefined
            : OPENROUTER_RESETS[data.limit_reset];
    return {
        checked: now,
        state: left <= 0 ? "refused" : "ok",
        windows: [
            {
                id: "key",
                name: reset?.name ?? "Key cap",
                ...(reset?.length === undefined
                    ? {}
                    : { length: reset.length }),
                money: { cap, left },
                used: cap > 0 ? percent(((cap - left) / cap) * 100) : 100,
            },
        ],
    };
}

/** `value` as a percent the protocol takes: from 0 to 100, to a tenth. */
function percent(value: number): number {
    const used = Math.max(0, Math.min(100, value));
    // A use short of the whole stays short of it once rounded, so
    // that only a limit reached reads as reached.
    return used >= 100 ? 100 : Math.min(Math.round(used * 10) / 10, 99.9);
}
