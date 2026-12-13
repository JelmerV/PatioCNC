#!/usr/bin/env python3
"""GitHub CLI adapter for the sprint protocol. Run from a trusted checkout."""

import argparse
from contextlib import contextmanager
import fcntl
from importlib import import_module
import json
from pathlib import Path
import re
import subprocess
import sys
from urllib.parse import quote

sprint = import_module("check-sprint")
PR_FIELDS = "number,state,isDraft,author,baseRefName,headRefName,headRefOid,isCrossRepository,body,mergeCommit,mergeStateStatus,autoMergeRequest"
AUTH_PREFIX = "Sprint-Authorization: "


def run(*command):
    return subprocess.check_output(command, text=True).strip()


def gh(repo, *args):
    return run("gh", *args, "--repo", f"github.com/{repo}")


def github_api(endpoint, *, pages=False):
    args = ("--paginate",) if pages else ()
    output = run("gh", "api", "--hostname", "github.com", *args, endpoint)
    if not pages:
        return json.loads(output)
    decoder = json.JSONDecoder()
    result = []
    while output:
        page, end = decoder.raw_decode(output)
        result.append(page)
        output = output[end:].lstrip()
    return result


def api(repo, endpoint, *, pages=False):
    return github_api(f"repos/{repo}/{endpoint}", pages=pages)


def items(repo, endpoint):
    return [item for page in api(repo, endpoint, pages=True) for item in page]


def actor(entry):
    return {"login": (entry.get("user") or {}).get("login", "")}


def pull(repo, number, *, discussion=False):
    pr = json.loads(gh(repo, "pr", "view", str(number), "--json", PR_FIELDS))
    if discussion:
        pr["comments"] = [
            {"author": actor(entry), "body": entry.get("body"), "createdAt": entry["created_at"],
             "updatedAt": entry["updated_at"], "id": entry["id"]}
            for entry in items(repo, f"issues/{number}/comments?per_page=100")
        ]
        pr["reviews"] = [
            {"author": actor(entry), "state": entry["state"], "commit": {"oid": entry["commit_id"]},
             "body": entry.get("body"), "submittedAt": entry.get("submitted_at"), "id": entry["id"]}
            for entry in items(repo, f"pulls/{number}/reviews?per_page=100")
        ]
    return pr


def is_target(branch):
    return bool(isinstance(branch, str) and re.fullmatch(r"sprint/[a-zA-Z0-9][a-zA-Z0-9._-]*", branch))


def read_authorization(pr, target, coordinator):
    """Recover the last trusted authorization amendment from the consolidated draft."""
    if (pr.get("state"), pr.get("isDraft"), pr.get("baseRefName"), pr.get("headRefName")) != (
        "OPEN", True, "main", target
    ) or pr.get("isCrossRepository") or not is_target(target) or not coordinator:
        raise ValueError("expected an open consolidated sprint draft targeting main")
    records = [entry for entry in pr["comments"]
               if entry["author"]["login"].lower() == coordinator.lower()
               and (entry.get("body") or "").startswith(AUTH_PREFIX)]
    if not records:
        raise ValueError("missing trusted Sprint-Authorization comment")
    record = max(records, key=lambda entry: (entry.get("createdAt", ""), entry.get("id", 0)))
    manifest = json.loads(record["body"][len(AUTH_PREFIX):], object_pairs_hook=sprint.unique_object)
    if not isinstance(manifest, dict) or manifest.get("target") != target:
        raise ValueError("authorization targets a different sprint branch")
    tasks = manifest.get("tasks")
    budgets = manifest.get("budgets")
    exclusions = manifest.get("exclusions")
    reviewers = manifest.get("reviewers")
    branches = manifest.get("integration_branches")
    if not isinstance(tasks, list) or not tasks or not isinstance(budgets, dict):
        raise ValueError("authorization must name approved tasks and budgets")
    if (type(budgets.get("correction_cycles")) is not int or
            not 0 <= budgets["correction_cycles"] <= sprint.MAX_CORRECTION_CYCLES or
            type(budgets.get("task_limit")) is not int or len(tasks) > budgets["task_limit"]):
        raise ValueError("invalid correction-cycle or task budget")
    if not all(isinstance(value, list) and all(isinstance(item, str) and item.strip() for item in value)
               for value in (exclusions, reviewers, branches)):
        raise ValueError("authorization must list exclusions, reviewers and additional integration branches")
    if not all(is_target(branch) for branch in branches):
        raise ValueError("additional integration branches must be authorized sprint branches")
    task_ids = set()
    task_branches = set()
    for task in tasks:
        if not isinstance(task, dict):
            raise ValueError("invalid authorized task")
        tid, branch, owns, deps = (task.get(key) for key in ("id", "branch", "owns", "depends_on"))
        if (not isinstance(tid, str) or not tid.strip() or tid in task_ids or
                not isinstance(branch, str) or branch in task_branches or branch in {target, "main"} or
                not isinstance(owns, list) or not owns or not isinstance(deps, list) or
                not all(isinstance(item, str) and item.strip() for item in owns + deps)):
            raise ValueError("authorized tasks require unique IDs and branches, owned paths and dependencies")
        if "pr" in task and (type(task["pr"]) is not int or task["pr"] < 1):
            raise ValueError("authorized task PR number must be positive")
        task_ids.add(tid)
        task_branches.add(branch)
    remaining = {task["id"]: set(task["depends_on"]) for task in tasks}
    while remaining:
        roots = {tid for tid, deps in remaining.items() if not deps}
        if not roots:
            raise ValueError("authorized dependencies contain an unknown task or cycle")
        remaining = {tid: deps - roots for tid, deps in remaining.items() if tid not in roots}
    return manifest


def remote_head(repo, target):
    return api(repo, f"git/ref/heads/{quote(target, safe='/')}")["object"]["sha"]


def fetch_candidate(repo, target, number):
    # Explicit repository and immutable PR ref, independent of the current checkout's default branch or fork.
    remote = f"https://github.com/{repo}.git"
    run("git", "fetch", "--no-tags", remote, f"refs/heads/{target}", f"refs/pull/{number}/head")
    fetch_head = Path(run("git", "rev-parse", "--path-format=absolute", "--git-path", "FETCH_HEAD"))
    refs = fetch_head.read_text().splitlines()
    shas = [line.split("\t", 1)[0] for line in refs]
    if len(shas) != 2 or not all(sprint.FULL_SHA.fullmatch(sha) for sha in shas):
        raise ValueError("could not resolve both target and candidate from Git")
    return shas


def workflow_jobs(repo, pr, target_head):
    number, sha = pr["number"], pr["headRefOid"]
    runs = [
        entry for page in api(repo, f"actions/workflows/ci.yml/runs?event=pull_request&head_sha={sha}&per_page=100",
                              pages=True)
        for entry in page["workflow_runs"]
        if entry["head_sha"] == sha and entry["event"] == "pull_request"
        and entry["path"].split("@", 1)[0] == ".github/workflows/ci.yml"
        and any(link["number"] == number and link["head"]["sha"] == sha
                and link["base"]["ref"] == pr["baseRefName"] and link["base"]["sha"] == target_head
                for link in entry["pull_requests"])
    ]
    if not runs:
        return [], None
    latest = max(runs, key=lambda entry: entry["id"])
    run_id, attempt = latest["id"], latest["run_attempt"]
    jobs = [
        job for page in api(repo, f"actions/runs/{run_id}/attempts/{attempt}/jobs?per_page=100", pages=True)
        for job in page["jobs"]
    ]
    return jobs, (run_id, attempt, latest["status"], latest["conclusion"])


def open_claims(repo, envelope, candidate):
    claims = []
    for entry in items(repo, "pulls?state=open&per_page=100"):
        number = entry["number"]
        if number in {envelope, candidate}:
            continue
        files = items(repo, f"pulls/{number}/files?per_page=100")
        current = api(repo, f"pulls/{number}")
        if (current["state"] != "open" or any(current[key]["sha"] != entry[key]["sha"] for key in ("base", "head"))
                or any(current[key] != entry[key] for key in ("body", "updated_at"))
                or len(files) != current["changed_files"]):
            raise ValueError(f"PR #{number} changed while reading ownership or has incomplete file metadata; retry")
        paths = [file["filename"] for file in files]
        paths.extend(file["previous_filename"] for file in files if "previous_filename" in file)
        claims.append({"number": number, "body": entry["body"], "files": paths,
                       "headRefName": entry["head"]["ref"], "baseRefName": entry["base"]["ref"]})
    return claims


def merged_prs(repo, target, manifest, numbers=()):
    refs = {target, "main", *manifest["integration_branches"]}
    branches = {task["branch"] for task in manifest["tasks"]}
    matches = set(numbers)
    for branch in sorted(refs):
        for entry in items(repo, f"pulls?state=closed&base={quote(branch, safe='')}&per_page=100"):
            if entry.get("merged_at") and entry["head"]["ref"] in branches:
                matches.add(entry["number"])
    return [pull(repo, number) for number in sorted(matches)]


def destination_fence(repo, target):
    """Prove that GitHub denies this CLI principal updates to every other branch."""
    actor = github_api("user")
    if actor.get("type") != "User":
        return ["protection: the destination fence requires an auditable GitHub user credential"]
    login = actor["login"].lower()
    for entry in items(repo, "rulesets?includes_parents=true&per_page=100"):
        if entry.get("enforcement") != "active" or entry.get("target") != "branch":
            continue
        if entry.get("source_type") != "Repository":
            continue
        rule = api(repo, f"rulesets/{entry['id']}")
        conditions = rule.get("conditions", {}).get("ref_name", {})
        if conditions != {"include": ["~ALL"], "exclude": [f"refs/heads/{target}"]}:
            continue
        if not any(item["type"] == "update" and not item.get("parameters", {}).get("update_allows_fetch_and_merge")
                   for item in rule.get("rules", [])):
            continue
        # GitHub hides bypass_actors under credentials that cannot audit the rule.
        bypass = rule.get("bypass_actors")
        if not isinstance(bypass, list):
            continue
        for actor in bypass:
            kind = actor["actor_type"]
            if kind == "DeployKey":
                # gh invokes GitHub's HTTPS API, so it cannot use an SSH deploy key identity.
                continue
            if kind != "Team":
                break
            pages = github_api(f"teams/{actor['actor_id']}/members?per_page=100", pages=True)
            if any(member["login"].lower() == login for page in pages for member in page):
                break
        else:
            return []
    return ["protection: could not prove the merge credential is fenced to the authorized destination"]


def protection(repo, target, pr):
    """Require a server-side up-to-date rule in addition to the local lock."""
    rules = api(repo, f"rules/branches/{quote(target, safe='')}")
    required = [rule["parameters"] for rule in rules if rule["type"] == "required_status_checks"]
    strict = any(item.get("strict_required_status_checks_policy") and
                 any(check.get("context") == "test" and check.get("integration_id") == 15368
                     for check in item.get("required_status_checks", []))
                 for item in required)
    branch = api(repo, f"branches/{quote(target, safe='')}")
    if branch["protected"] and not strict:
        # Legacy branch protection is separate from rulesets. Unreadable protection fails closed.
        try:
            classic = api(repo, f"branches/{quote(target, safe='')}/protection/required_status_checks")
        except subprocess.CalledProcessError:
            classic = {}
        strict = bool(classic.get("strict") and any(
            check.get("context") == "test" and check.get("app_id") == 15368 for check in classic.get("checks", [])
        ))
    problems = []
    if not strict:
        problems.append("protection: the sprint branch needs strict up-to-date required status checks")
    if any(rule["type"] == "merge_queue" for rule in rules) or pr.get("autoMergeRequest"):
        problems.append("protection: queued or deferred merges are outside the serialized integration protocol")
    if pr["mergeStateStatus"] != "CLEAN":
        problems.append(f"protection: GitHub merge state is {pr['mergeStateStatus']}; expected CLEAN")
    return problems


def task_constraints(pr, manifest, merged, target, target_head):
    # The candidate is selected by the approved branch and optional pinned PR number.
    task = next((entry for entry in manifest["tasks"] if sprint.match_pr_for_task(entry, [pr])), None)
    if task is None or pr["isCrossRepository"]:
        return ["authorization: candidate does not match an approved task branch or pinned PR"]
    problems = []
    if task.get("pr") is None:
        problems.append("authorization: coordinator must pin the task PR number before integration")
    owned, _ = sprint.parse_owns(sprint.parse_contract(pr.get("body") or "").get("Owns", ""))
    approved = {pattern for path in task["owns"] for pattern in sprint.expand_braces(sprint.normalize_path(path))}
    if set(owned) != approved:
        problems.append("authorization: candidate claims differ from the approved task")
    exclusions = (pattern for path in manifest["exclusions"] for pattern in sprint.expand_braces(path))
    files = sprint.git_changed_files(".", target_head, pr["headRefOid"])
    for excluded in exclusions:
        if any(sprint.path_matches_own(path, excluded) for path in files):
            problems.append(f"authorization: changed files touch excluded path {excluded!r}")
    by_id = {entry["id"]: entry for entry in manifest["tasks"]}
    for dep in task["depends_on"]:
        prereq = sprint.match_pr_for_task(by_id[dep], merged)
        if not prereq or not sprint.dependency_present(prereq, target, manifest["integration_branches"], ".", target_head):
            problems.append(f"dependency: approved prerequisite task {dep!r} is absent from target ancestry")
    return problems


def snapshot(repo, target, number, envelope, coordinator):
    authorization = pull(repo, envelope, discussion=True)
    manifest = read_authorization(authorization, target, coordinator)
    pr = pull(repo, number, discussion=True)
    if pr["author"]["login"].lower() == coordinator.lower():
        raise ValueError("coordinator GitHub identity must be isolated from the task PR author")
    target_head, head = fetch_candidate(repo, target, number)
    if head != pr["headRefOid"] or target_head != remote_head(repo, target):
        raise ValueError("GitHub metadata and fetched refs disagree; retry after they settle")
    pr["ciJobs"], ci_run = workflow_jobs(repo, pr, target_head)
    claims = open_claims(repo, envelope, number)
    numbers, _ = sprint.parse_depends_on(sprint.parse_contract(pr.get("body") or "").get("Depends on", ""))
    merged = merged_prs(repo, target, manifest, numbers)
    problems, _ = sprint.check_eligible(
        pr, authorized_target=target, open_prs=claims, merged_prs=merged, repo=".",
        target_head=target_head, coordinator=coordinator, reviewers=manifest["reviewers"],
        branches=manifest["integration_branches"], budget=manifest["budgets"]["correction_cycles"],
    )
    if not ci_run or ci_run[2:] != ("completed", "success"):
        problems.append("ci: no completed successful Tests run for this PR, head and base")
    problems.extend(task_constraints(pr, manifest, merged, target, target_head))
    problems.extend(protection(repo, target, pr))
    problems.extend(destination_fence(repo, target))
    return {"target_head": target_head, "head": head, "problems": problems, "ci_run": ci_run,
            "state": [manifest, pr, claims, merged]}


@contextmanager
def integration_lock(repo, target):
    # Git's common directory is shared by every linked worktree on the integration host.
    git_dir = Path(run("git", "rev-parse", "--path-format=absolute", "--git-common-dir"))
    lock_dir = git_dir / "sprint-integration"
    lock_dir.mkdir(exist_ok=True)
    key = quote(f"{repo.lower()}/{target}", safe="")
    with (lock_dir / key).open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def integrate(repo, target, number, envelope, coordinator, *, merge=False):
    with integration_lock(repo, target):
        first = snapshot(repo, target, number, envelope, coordinator)
        if not merge or first["problems"]:
            return first
        fresh = snapshot(repo, target, number, envelope, coordinator)
        if fresh != first or remote_head(repo, target) != fresh["target_head"]:
            fresh["problems"].append("state: remote eligibility changed before merge; retry from fresh evidence")
        if fresh["problems"]:
            return fresh
        current = pull(repo, number)
        if any(current[key] != fresh["state"][1][key] for key in PR_FIELDS.split(",")):
            fresh["problems"].append("state: PR changed immediately before merge")
            return fresh
        gh(repo, "pr", "merge", str(number), "--merge", "--match-head-commit", fresh["head"])
        merged = pull(repo, number)
        if merged["state"] != "MERGED" or merged["baseRefName"] != target:
            raise ValueError("GitHub did not report an immediate merge into the authorized sprint branch")
        fresh["merged"] = merged["mergeCommit"]["oid"]
        updated, _ = fetch_candidate(repo, target, number)
        if not sprint.git_is_ancestor(".", fresh["merged"], updated):
            raise ValueError("merged commit is absent from the refreshed target")
        return fresh


def recover(repo, target, envelope, coordinator):
    authorization = pull(repo, envelope, discussion=True)
    manifest = read_authorization(authorization, target, coordinator)
    target_head, _ = fetch_candidate(repo, target, envelope)
    if target_head != remote_head(repo, target):
        raise ValueError("target changed during recovery; retry")
    claims = open_claims(repo, envelope, None)
    open_prs = []
    numbers = set()
    for claim in claims:
        if claim["baseRefName"] != target or not any(
            sprint.match_pr_for_task(task, [claim]) for task in manifest["tasks"]
        ):
            continue
        pr = pull(repo, claim["number"], discussion=True)
        if pr["isCrossRepository"]:
            continue
        current, head = fetch_candidate(repo, target, pr["number"])
        if current != target_head or head != pr["headRefOid"]:
            raise ValueError("refs changed during recovery; retry")
        pr["ciJobs"], _ = workflow_jobs(repo, pr, target_head)
        pr["files"] = claim["files"]
        refs, _ = sprint.parse_depends_on(sprint.parse_contract(pr.get("body") or "").get("Depends on", ""))
        numbers.update(refs)
        open_prs.append(pr)
    merged = merged_prs(repo, target, manifest, numbers)
    tasks = sprint.reconstruct_sprint(
        manifest["tasks"], target=target, open_prs=open_prs, ownership_prs=claims, merged_prs=merged,
        repo=".", target_head=target_head, coordinator=coordinator, reviewers=manifest["reviewers"],
        branches=manifest["integration_branches"], budget=manifest["budgets"]["correction_cycles"],
    )
    for task in tasks:
        if task["status"] == "ready-to-merge":
            task["status"] = "run-integration-check"
    return {"authorization": manifest, "target_head": target_head, "tasks": tasks}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("recover", "check", "merge"))
    parser.add_argument("--repo", required=True, help="GitHub.com owner/repository")
    parser.add_argument("--target", required=True)
    parser.add_argument("--envelope", type=int, required=True, help="consolidated draft PR number")
    parser.add_argument("--coordinator", required=True, help="trusted login established outside the PR")
    parser.add_argument("--pr", type=int)
    args = parser.parse_args()
    if not is_target(args.target) or not re.fullmatch(r"[\w.-]+/[\w.-]+", args.repo):
        parser.error("expected a sprint/<slug> target and owner/repository")
    if args.command != "recover" and not args.pr:
        parser.error("--pr is required for check or merge")
    try:
        if args.command == "recover":
            result = recover(args.repo, args.target, args.envelope, args.coordinator)
        else:
            result = integrate(args.repo, args.target, args.pr, args.envelope, args.coordinator,
                               merge=args.command == "merge")
            result.pop("state", None)
        print(json.dumps(result, indent=2))
        return 1 if result.get("problems") else 0
    except (ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"sprint-github: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
