"""Private entry point for the Windows desktop client and its model checks."""

import asyncio
import io
import json
import os
import secrets
import sys

from .config import Config, check_base_url, split_spec
from .providers import Frame, Message, get_provider


def desktop_config() -> Config:
    # Never mix the GUI endpoint with credentials/config from a user's CLI.
    spec = os.environ["FREEFALL_DESKTOP_MODEL"]
    vendor, model = split_spec(spec)
    cfg = Config(provider=spec, decider="local", stt="off", confirmations=True, app_notes=False, stt_language="zh")
    cfg.key_envs = {vendor: ["FREEFALL_DESKTOP_KEY"]}
    if spec != "fake:demo":
        if vendor not in ("openai", "openai-compatible", "openrouter", "anthropic", "gemini", "ollama", "deepseek"):
            raise ValueError("unsupported provider")
        if not model:
            raise ValueError("missing model")
        endpoint = os.environ["FREEFALL_DESKTOP_URL"]
        check_base_url(vendor, endpoint)
        cfg.base_urls[vendor] = endpoint
    return cfg


async def models(cfg: Config) -> list[str]:
    from .providers._http import client

    vendor, _ = split_spec(cfg.provider)
    key = cfg.api_key(vendor)
    headers = {}
    if key:
        if vendor == "anthropic":
            headers = {"x-api-key": key, "anthropic-version": "2023-06-01"}
        elif vendor == "gemini":
            headers = {"x-goog-api-key": key}
        else:
            headers = {"Authorization": f"Bearer {key}"}
    base = cfg.base_url(vendor)
    response = await client(base).get(base + "/models", headers=headers, timeout=12)
    response.raise_for_status()
    data = response.json()
    if vendor == "gemini":
        return sorted(row["name"].removeprefix("models/") for row in data["models"])
    return sorted(row["id"] for row in data["data"] if isinstance(row.get("id"), str))


async def probe(cfg: Config) -> bool:
    """Ask about a random synthetic image. Never read the user's desktop."""
    from PIL import Image

    color = secrets.choice(("red", "blue", "green", "yellow"))
    buf = io.BytesIO()
    Image.new("RGB", (128, 128), color).save(buf, format="JPEG")
    image = Frame(buf.getvalue(), 128, 128, 0)
    prompt = "What color is this image? Answer only red, blue, green or yellow."
    provider = get_provider(cfg.provider, cfg)
    reply = ""
    async for chunk in provider.stream([Message("user", prompt)], images=[image], max_tokens=80):
        reply += chunk
    return color == reply.strip().lower().strip(".!。")


async def check(action: str) -> dict:
    try:
        cfg = desktop_config()
        if action == "models":
            return {"models": await asyncio.wait_for(models(cfg), 20)}
        if await asyncio.wait_for(probe(cfg), 60):
            return {"ok": True}
        return {"error": "模型已回复，但未通过图片识别测试。请确认模型支持视觉输入。"}
    except TimeoutError:
        return {"error": "请求超时，请检查网络、服务地址或本地模型状态。"}
    except Exception as exc:
        status = getattr(exc, "status", None) or getattr(getattr(exc, "response", None), "status_code", None)
        if status in (401, 403):
            return {"error": "鉴权失败，请检查 API Key 和模型访问权限。"}
        if status == 429:
            return {"error": "服务限流或额度不足，请稍后再试。"}
        if action == "models":
            return {"error": "无法获取列表，请检查接口地址或手动填写模型名。"}
        return {"error": "测试失败，请检查接口地址、模型名、密钥和图片输入支持。"}


def main() -> None:
    action = sys.argv[1]
    if action in ("extract", "plan"):
        from .desktop_workflow import prepare

        payload = json.load(sys.stdin)
        print(json.dumps(asyncio.run(prepare(payload, desktop_config() if action == "plan" else None))))
    elif action in ("models", "probe"):
        print(json.dumps(asyncio.run(check(action)), ensure_ascii=True))
    elif action == "serve":
        from .cli import exit_with_app
        from .server import Hub, listen, take_owner_token, ws_logger

        if len(os.environ.get("FREEFALL_OWNER_TOKEN", "")) < 32:
            raise ValueError("missing launcher")
        exit_with_app()

        # One task per child. No separate MCP control port or token file.
        async def serve_desktop():
            cfg = desktop_config()
            cfg.desktop_workflow = os.environ.get("FREEFALL_DESKTOP_WORKFLOW") == "1"
            hub = Hub(cfg, owner_token=take_owner_token())
            async with listen(
                hub.websocket, "127.0.0.1", int(sys.argv[2]), max_size=8 << 20, origins=[None], logger=ws_logger()
            ):
                await asyncio.Future()

        asyncio.run(serve_desktop())
    else:
        raise ValueError("unknown desktop action")


if __name__ == "__main__":
    main()
