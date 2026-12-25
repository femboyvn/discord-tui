"""Check repository guide links and the public configuration example."""

from pathlib import Path
import re
from urllib.parse import unquote, urlsplit


ROOT = Path(__file__).resolve().parents[1]


def anchors(path):
    result = set()
    for heading in re.findall(r"^#{1,6} (.+)$", path.read_text(encoding="utf-8"), re.M):
        clean = re.sub(r"[^\w -]", "", heading.lower()).replace(" ", "-")
        result.add(clean)
    return result


def main():
    failures = []
    count = 0
    for path in sorted(ROOT.glob("*.md")):
        text = path.read_text(encoding="utf-8")
        for target in re.findall(r"\[[^\]]+\]\(([^)\s]+)\)", text):
            url = urlsplit(target)
            if url.scheme or url.netloc:
                continue
            count += 1
            local = path.parent / unquote(url.path) if url.path else path
            if not local.exists():
                failures.append(f"{path.name} links to missing {target}")
            elif url.fragment and unquote(url.fragment) not in anchors(local):
                failures.append(f"{path.name} has a missing anchor in {target}")
    plan = (ROOT / "PLAN.md").read_text(encoding="utf-8")
    example = (ROOT / "examples/config.toml").read_text(encoding="utf-8")
    if f"```toml\n{example}```" not in plan:
        failures.append("examples/config.toml differs from the product plan")
    if failures:
        raise SystemExit("\n".join(failures))
    print(f"Checked {count} relative links and the sample configuration.")


if __name__ == "__main__":
    main()
