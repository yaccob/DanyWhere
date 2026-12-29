// DanyWhere: what `get_workflow_editing` gives for a workflow the program
// shows (`components/settings/workflow/testdata/views.json`), for the checks
// that look at the built page: its exits as the diagram takes them, and the
// two commands from outside every circle takes, as the lists' workflow has
// them (`danywhere_core::workflow::from_lists`).
import type { EditableExit, WorkflowEditing, WorkflowView } from "@/bindings";

export const editingOfView = ({
  diagram,
  hold_ms,
}: WorkflowView): WorkflowEditing => {
  const circleOf = (state: number | null) =>
    state === null ? 0 : diagram.states[state].circle;
  const exits = new Map<string, EditableExit>();
  for (const way of diagram.transitions) {
    if (!way.exit || exits.has(way.exit)) continue;
    const ends = way.steps.some(({ action }) => action === "stop_recording");
    exits.set(way.exit, {
      id: way.exit,
      from: circleOf(way.from),
      on: way.on,
      keys: way.keys,
      ms: null,
      to: circleOf(way.to),
      steps: way.steps.map(({ action }) => ({ do: action })),
      pieces: null,
      end: ends ? `end-${way.exit}` : null,
      phase: circleOf(way.from) === 0 ? "idle" : "text",
      entry: null,
    });
  }
  const circles = [
    ...new Set([
      0,
      ...[...exits.values()].flatMap(({ from, to }) => [from, to]),
    ]),
  ];
  const commands = circles.flatMap((circle) =>
    ["toggle", "toggle_post_process"].map(
      (keys): EditableExit => ({
        id: `${keys}-${circle}`,
        from: circle,
        on: "command",
        keys,
        ms: null,
        to: circle === 0 ? (circles[1] ?? 0) : 0,
        steps: [],
        pieces: null,
        end: circle === 0 ? null : `end-${keys}-${circle}`,
        phase: circle === 0 ? "idle" : "text",
        entry: null,
      }),
    ),
  );
  const factory = {
    earlier_dictations: false,
    pieces: {
      text: { along: true, after: "disabled" },
      context: { along: true, after: "kept" },
    },
  };
  return {
    editable: true,
    runs: true,
    changed: false,
    hold_ms,
    own_entries: 0,
    circles,
    circle_names: [],
    keys_at: [],
    others_unheard: null,
    exits: [...exits.values(), ...commands],
    defaults: factory,
    factory,
    parameters: [],
  };
};
