import json
import os
import re
import sys
import urllib.error
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

NEXT_LINK_RE = re.compile(r'<([^>]+)>;\s*rel="next"')
MAX_EVENTS = 1500
MAX_HOURS = 2160
MAX_RELEASES = 100


def classify_asset(name: str) -> str:
    low = (name or "").lower()
    if low.endswith(".exe"):
        return "setup"
    if low.endswith(".nupkg"):
        return "nupkg"
    return "other"


def fetch_json(url: str, token: str):
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": "Sipsak-Download-Tracker/1.0",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"

    req = urllib.request.Request(url, headers=headers)
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            body = resp.read().decode("utf-8")
            link = resp.headers.get("Link") or ""
            return json.loads(body), link
    except urllib.error.HTTPError as e:
        detail = e.read().decode("utf-8", errors="replace")[:300]
        raise RuntimeError(f"GitHub API HTTP {e.code}: {detail}") from e
    except urllib.error.URLError as e:
        raise RuntimeError(f"GitHub API baglanti hatasi: {e}") from e


def fetch_all_releases(repo: str, token: str) -> list:
    releases = []
    url = f"https://api.github.com/repos/{repo}/releases?per_page=100"
    while url:
        batch, link = fetch_json(url, token)
        if not isinstance(batch, list):
            break
        for rel in batch:
            if not isinstance(rel, dict) or rel.get("draft"):
                continue
            releases.append(rel)
        m = NEXT_LINK_RE.search(link)
        url = m.group(1) if m else ""
    releases.sort(key=lambda r: r.get("published_at") or "", reverse=True)
    return releases


def main() -> int:
    repo = (os.environ.get("REPO") or "Kenishii0/Sipsak").strip()
    token = (os.environ.get("GITHUB_TOKEN") or "").strip()
    out_path = Path(os.environ.get("STATS_OUT") or "downloads.json")

    now_iso = datetime.now(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")
    hour_key = now_iso[:13]

    prev = None
    if out_path.is_file():
        try:
            loaded = json.loads(out_path.read_text(encoding="utf-8"))
            if isinstance(loaded, dict) and isinstance(loaded.get("assets"), dict):
                prev = loaded
        except Exception as exc:
            print(f"Uyari: onceki json okunamadi, sifirdan baslaniyor: {exc}", file=sys.stderr)

    raw_releases = fetch_all_releases(repo, token)

    current_assets = {}
    release_rows = []
    totals = {"all": 0, "setup": 0, "nupkg": 0, "other": 0}

    for rel in raw_releases:
        tag = str(rel.get("tag_name") or "").strip()
        if not tag:
            continue
        rel_assets = []
        for asset in rel.get("assets") or []:
            if not isinstance(asset, dict):
                continue
            name = str(asset.get("name") or "").strip()
            if not name:
                continue
            count = int(asset.get("download_count") or 0)
            kind = classify_asset(name)
            key = f"{tag}::{name}"
            current_assets[key] = {
                "tag": tag,
                "name": name,
                "kind": kind,
                "count": count,
            }
            totals["all"] += count
            totals[kind] += count
            rel_assets.append({"name": name, "kind": kind, "count": count})

        rel_assets.sort(key=lambda a: (0 if a["kind"] == "setup" else (1 if a["kind"] == "nupkg" else 2), a["name"].lower()))
        release_rows.append(
            {
                "tag": tag,
                "name": str(rel.get("name") or tag),
                "published_at": str(rel.get("published_at") or ""),
                "assets": rel_assets,
            }
        )

    is_baseline = prev is None
    if is_baseline:
        started_at = now_iso
        prev_checked_at = None
        hourly = {}
        events = []
        print(f"Ilk olcum kaydedildi: {len(current_assets)} dosya, toplam={totals['all']}.")
    else:
        started_at = str(prev.get("started_at") or now_iso)
        prev_checked_at = str(prev.get("checked_at") or now_iso)
        prev_assets = prev.get("assets") or {}
        hourly = dict(prev.get("hourly") or {})
        events = list(prev.get("events") or [])

        new_count = 0
        for key, info in current_assets.items():
            prev_cnt = int(prev_assets.get(key, 0) or 0)
            delta = info["count"] - prev_cnt
            if delta > 0:
                events.append(
                    {
                        "ts": now_iso,
                        "from_ts": prev_checked_at,
                        "tag": info["tag"],
                        "asset": info["name"],
                        "kind": info["kind"],
                        "delta": delta,
                        "total": info["count"],
                    }
                )
                bucket = hourly.get(hour_key)
                if not isinstance(bucket, dict):
                    bucket = {"all": 0, "setup": 0, "nupkg": 0, "other": 0}
                bucket["all"] = int(bucket.get("all", 0)) + delta
                bucket[info["kind"]] = int(bucket.get(info["kind"], 0)) + delta
                hourly[hour_key] = bucket
                new_count += delta

        if len(events) > MAX_EVENTS:
            events = events[-MAX_EVENTS:]
        if len(hourly) > MAX_HOURS:
            keep = sorted(hourly.keys())[-MAX_HOURS:]
            hourly = {k: hourly[k] for k in keep}
        print(f"Kontrol tamam: yeni indirme=+{new_count}, toplam={totals['all']}.")

    payload = {
        "repo": repo,
        "schema_version": 1,
        "started_at": started_at,
        "checked_at": now_iso,
        "prev_checked_at": prev_checked_at,
        "totals": totals,
        "assets": {k: v["count"] for k, v in sorted(current_assets.items())},
        "releases": release_rows[:MAX_RELEASES],
        "hourly": hourly,
        "events": events,
    }

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(
        json.dumps(payload, ensure_ascii=False, separators=(",", ":")),
        encoding="utf-8",
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())