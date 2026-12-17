//! The V-carve's own safety audits: the emitted moves of the operation against the clamps, the machine's travel and the holder, and
//! the tool's stick-out against the depth it cuts. Each refusal is a typed failure (`NoteCode`), with the place and the clamp.
use super::*;

/// Audit the actual operation slice, including emitter-added moves and cached paths.
pub(in crate::toolpath) fn validate_emitted_moves(
    moves: &[Move],
    tools: &ResolvedTools,
    input: &OpInput,
    prep: &Prepared,
    cancel: &Cancel,
) -> Result<(), GenError> {
    let Some(VCarvePrep::Ready(ready)) = prep.inner.downcast_ref::<VCarvePrep>() else {
        return Ok(());
    };
    validate_emitted_move_segments(
        moves,
        tools,
        plan_env(input)?,
        ready.z0,
        ready.sz,
        input.k,
        cancel,
    )
}

pub(super) fn validate_emitted_move_segments(
    moves: &[Move],
    tools: &ResolvedTools,
    env: &PlanEnv,
    z0: f64,
    sz: f64,
    k: usize,
    cancel: &Cancel,
) -> Result<(), GenError> {
    use stock::obstacles::RetractHazard;
    let checkers = tools.map(|tool| stock::ObstacleChecker::new(env, tool, z0, sz));
    for (i, movement) in moves.iter().enumerate() {
        if i.is_multiple_of(256) && cancel.is_cancelled() {
            return Err(GenError::Cancelled);
        }
        let obs = checkers[movement.role.index()].as_ref().ok_or_else(|| {
            GenError::internal(format!(
                "Op {}: internal V-carve movement has no resolved tool",
                k + 1
            ))
        })?;
        let (at, to) = (movement.from, movement.to);
        let depth = (-at[2].min(to[2])).max(0.0);
        if let Some(hazard) = obs.movement_hazard(at, to, depth) {
            let id = tools.get(movement.role).map(|(t, _)| t.id.as_str());
            let (clamp, part) = match hazard {
                RetractHazard::ClampCutter { clamp } => (clamp, tr("the tool or shank")),
                RetractHazard::ClampHolder { clamp } => (clamp, tr("the tool holder")),
                _ => {
                    return Err(hazard
                        .describe(Note::error(
                            NoteCode::Other,
                            tr_f(
                                "Op {n}: V-carve movement is unsafe: {reason}",
                                &[("n", &(k + 1)), ("reason", &hazard.to_string())],
                            ),
                        ))
                        .tool(movement.role, id)
                        .at(at)
                        .into())
                }
            };
            let stage = if movement.role == ToolRole::Second {
                tr("flat clearing")
            } else {
                tr("V-bit machining")
            };
            return Err(Note::error(NoteCode::ClampCollision, tr_f(
                "Op {n}: {part} would hit clamp {clamp} during {stage} between {from} and {to} (stock coordinates in mm).",
                &[
                    ("n", &(k + 1)),
                    ("part", &part),
                    ("clamp", &(clamp + 1)),
                    ("stage", &stage),
                    ("from", &format!("{at:.3?}")),
                    ("to", &format!("{to:.3?}")),
                ],
            ))
            .tool(movement.role, id)
            .at(at)
            .value("clamp", (clamp + 1) as f64, Unit::Count)
            .value("to_x", to[0], Unit::Mm)
            .value("to_y", to[1], Unit::Mm)
            .value("to_z", to[2], Unit::Mm)
            .into());
        }
    }
    Ok(())
}

/// With the machine's holder check on, refuse an operation whose V-bit or flat end mill would cut
/// deeper below the real stock top (Z = 0) than it sticks out of its holder: the holder would
/// reach the stock during the cut itself, not only between cuts.
pub(super) fn stickout_check(m: &PlanEnv, ready: &VCarveReady, k: usize) -> Result<(), GenError> {
    if !(m.holder_on && m.holder.is_some_and(|d| d.is_finite() && d > 0.0)) {
        return Ok(());
    }
    let v_depth = ready
        .medial_graphs
        .iter()
        .map(MedialGraph::max_depth)
        .chain(ready.paths.iter().map(VPath::max_depth))
        .chain(std::iter::once(ready.floor_strategies.max_depth()))
        .fold(0.0_f64, f64::max);
    let flat = ready.flat_clear.as_ref().map(|fc| {
        (
            &fc.tool,
            fc.layers.iter().map(|l| -l.depth).fold(0.0_f64, f64::max),
        )
    });
    for (role, (tool, depth)) in [ToolRole::Main, ToolRole::Second]
        .into_iter()
        .zip(std::iter::once((&ready.tool, v_depth)).chain(flat))
    {
        // planner depths are below `z0` (the air-cut lift); the stock top is at Z = 0
        let real = depth - ready.z0;
        if tool.stick.is_finite() && tool.stick > 0.0 && real > 0.0 && real + 0.015 >= tool.stick {
            // the depth the operation asks for (its V-carve depth, or its flat depth for the end mill), or a tool that sticks out further
            let setting = if role == ToolRole::Main {
                Setting::Depth
            } else {
                Setting::Flat
            };
            return Err(Note::error(NoteCode::HolderReach, tr_f(
                "Op {n}: {tool} sticks out {stick} mm below its holder but cuts {depth} mm into the stock: the holder would reach the stock.",
                &[("n", &(k + 1)), ("tool", &tool.name), ("stick", &num(to_fixed(tool.stick, 2))), ("depth", &num(to_fixed(real, 2)))],
            ))
            .setting(setting)
            .tool(role, Some(&tool.id))
            .value("stick", tool.stick, Unit::Mm)
            .value("depth", real, Unit::Mm)
            .into());
        }
    }
    Ok(())
}
