/**
 * DanyWhere: every change at every box of the workflow in DANYWHERE_WORKFLOW,
 * played by `onlyThisBox.test.tsx` in several processes side by side, one for
 * each box and turn. A change the page never comes back from costs that change
 * only: its process is ended and the rest of the box goes to another. Every
 * line of theirs is printed at once ("EVERY …"), so that a run that is stopped
 * counts too.
 *
 * bun src/components/settings/workflow/testdata/everyBox.ts, with
 * DANYWHERE_PROCESSES (4), DANYWHERE_SECONDS (820) for the whole run,
 * DANYWHERE_FIRST=37,38 the states whose ways go first with all that begins or
 * ends a recording, DANYWHERE_KNOWN=<file> what a run before listed and played:
 * {"boxes": […], "done": ["<box>/<change>", …]}.
 */
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

interface Listed {
  at: number;
  froms: number[];
  recording: string | null;
  does: string[];
  changes: { kind: string; falls: boolean }[];
}
type Job = [at: number, nr: number];

const began = Date.now();
const env = process.env;
const PROCESSES = Number(env.DANYWHERE_PROCESSES ?? 4);
const SECONDS = Number(env.DANYWHERE_SECONDS ?? 820);
/** How long a change may take. */
const PATIENCE = 45_000;
const first = (env.DANYWHERE_FIRST ?? "")
  .split(",")
  .filter(Boolean)
  .map(Number);
const known: { boxes: Listed[]; done: string[] } =
  env.DANYWHERE_KNOWN && existsSync(env.DANYWHERE_KNOWN)
    ? JSON.parse(readFileSync(env.DANYWHERE_KNOWN, "utf8"))
    : { boxes: [], done: [] };
const folder = mkdtempSync(join(tmpdir(), "every-box-"));
const over = () => Date.now() - began > SECONDS * 1000;
const say = (what: string, of: unknown) =>
  console.log(`EVERY ${what} ${JSON.stringify(of)}`);

let files = 0;
/** Runs the test file with `more`; tells each line it writes and how it ended.
 * Without a new line for `patience` it is ended. */
const run = async (
  more: Record<string, string>,
  onLine: (what: string, of: any) => void,
  patience = PATIENCE,
): Promise<{ hung: boolean; code: number | null; output: string }> => {
  const lines = join(folder, `lines-${(files += 1)}`);
  writeFileSync(lines, "");
  const child = Bun.spawn(["bun", "test", "onlyThisBox"], {
    env: { ...env, ...more, DANYWHERE_LINES: lines },
    stdout: "pipe",
    stderr: "pipe",
  });
  const output = Promise.all([
    new Response(child.stdout).text(),
    new Response(child.stderr).text(),
  ]);
  let read = 0;
  let last = Date.now();
  let hung = false;
  const take = () => {
    const now = readFileSync(lines, "utf8");
    const end = now.lastIndexOf("\n") + 1;
    if (end <= read) return;
    for (const line of now.slice(read, end).split("\n").filter(Boolean)) {
      console.log(line);
      const [, what, of] = /^EVERY (\S+) (.*)$/.exec(line)!;
      onLine(what, JSON.parse(of));
    }
    read = end;
    last = Date.now();
  };
  let ended = false;
  void child.exited.then(() => (ended = true));
  while (!ended) {
    await Bun.sleep(150);
    take();
    hung = Date.now() - last > patience;
    if (hung || over()) {
      child.kill("SIGKILL");
      break;
    }
  }
  await child.exited;
  take();
  return { hung, code: child.exitCode, output: (await output).join("\n") };
};

const boxes: Listed[] = [...known.boxes];
if (boxes.length === 0) {
  const parts = Array.from({ length: PROCESSES }, (_, i) =>
    run(
      { DANYWHERE_LIST: `${i}/${PROCESSES}` },
      (_what, box) => boxes.push(box),
      180_000,
    ).then(({ hung, code, output }) => {
      if (code !== 0)
        say("list-broke", { i, hung, code, output: output.slice(-1500) });
    }),
  );
  await Promise.all(parts);
}
boxes.sort((a, b) => a.at - b.at);
const isFirst = ({ recording, does, froms }: Listed) =>
  recording !== null ||
  does.some((step) => /^(start|stop|cancel)_/.test(step)) ||
  froms.some((from) => first.includes(from));
const kinds = new Map<string, number>();
for (const { changes } of boxes)
  for (const { kind, falls } of changes) {
    const name = falls ? "left out: led back to where its key is down" : kind;
    kinds.set(name, (kinds.get(name) ?? 0) + 1);
  }
say("plan", {
  boxes: boxes.length,
  first: boxes.filter(isFirst).length,
  changes: boxes.reduce((n, { changes }) => n + changes.length, 0),
  kinds: Object.fromEntries(kinds),
  seconds: Math.round((Date.now() - began) / 1000),
});

const done = new Set(known.done);
const queue: Job[][] = [
  ...boxes.filter(isFirst),
  ...boxes.filter((box) => !isFirst(box)),
]
  .map(({ at, changes }) =>
    changes.flatMap(({ falls }, nr): Job[] =>
      falls || done.has(`${at}/${nr}`) ? [] : [[at, nr]],
    ),
  )
  .filter((jobs) => jobs.length > 0);
const all = queue.reduce((n, jobs) => n + jobs.length, 0);
let played = 0;

const worker = async () => {
  while (!over()) {
    const jobs = queue.shift();
    if (!jobs) return;
    const list = join(folder, `play-${(files += 1)}`);
    writeFileSync(list, JSON.stringify(jobs));
    let next = 0;
    let open: Job | null = null;
    const { hung, code, output } = await run(
      { DANYWHERE_PLAY: list },
      (what, { at, nr }) => {
        if (what === "start") open = [at, nr];
        else {
          open = null;
          played += 1;
          next += 1;
        }
      },
    );
    if (next === jobs.length) continue;
    if (over()) return;
    // The one it broke at is done with, what comes after it goes on.
    say(hung ? "hung" : "broke", {
      job: open ?? jobs[next],
      started: open !== null,
      code,
      output: output
        .split("\n")
        .filter((one) => /Error|^\s+at /.test(one))
        .slice(0, 6)
        .join(" | ")
        .split(process.cwd())
        .join(""),
    });
    const rest = jobs.slice(next + 1);
    if (rest.length > 0) queue.unshift(rest);
  }
};
const status = () =>
  say("status", {
    played,
    of: all,
    boxes: queue.length,
    seconds: Math.round((Date.now() - began) / 1000),
  });
const clock = setInterval(status, 30_000);
await Promise.all(Array.from({ length: PROCESSES }, worker));
clearInterval(clock);
status();
say("end", { played, left: all - played });
process.exit(0);
