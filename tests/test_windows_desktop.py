"""Windows GUI checks run without user keys or desktop capture."""

import base64
import io
import json
import os
import unittest
from unittest.mock import patch

import httpx
from PIL import Image

from freefall.desktop import check, desktop_config


class DesktopTests(unittest.IsolatedAsyncioTestCase):
    def setUp(self):
        self.enterContext(
            patch.dict(
                os.environ,
                {
                    "FREEFALL_DESKTOP_MODEL": "openai-compatible:vision",
                    "FREEFALL_DESKTOP_URL": "http://127.0.0.1:11434/v1",
                    "FREEFALL_DESKTOP_KEY": "fixture-only",
                    "OPENAI_API_KEY": "unrelated",
                },
                clear=True,
            )
        )

    def test_settings_are_isolated(self):
        cfg = desktop_config()
        self.assertIsNone(cfg.api_key("openai"))
        self.assertEqual(cfg.api_key("openai-compatible"), "fixture-only")
        self.assertTrue(cfg.confirmations)
        self.assertFalse(cfg.app_notes)
        self.assertEqual((cfg.decider, cfg.stt), ("local", "off"))
        os.environ["FREEFALL_DESKTOP_URL"] = "http://example.org/v1"
        with self.assertRaises(ValueError):
            desktop_config()

    async def test_models_and_vision(self):
        requests = []

        def handle(req):
            requests.append(req.url.path)
            self.assertEqual(req.headers["authorization"], "Bearer fixture-only")
            if req.method == "GET":
                return httpx.Response(200, json={"data": [{"id": "vision"}]})
            body = json.loads(req.content)
            self.assertEqual(body["model"], "vision")
            url = body["messages"][0]["content"][0]["image_url"]["url"]
            image = Image.open(io.BytesIO(base64.b64decode(url.split(",")[1])))
            self.assertEqual(image.size, (128, 128))
            msg = {"choices": [{"delta": {"content": "red"}}]}
            return httpx.Response(200, text="data: " + json.dumps(msg) + "\n\ndata: [DONE]\n\n")

        async with httpx.AsyncClient(transport=httpx.MockTransport(handle)) as client:
            with patch("freefall.providers._http.client", return_value=client), patch(
                "freefall.desktop.secrets.choice", return_value="red"
            ):
                self.assertEqual(await check("models"), {"models": ["vision"]})
                self.assertEqual(await check("probe"), {"ok": True})
        self.assertEqual(requests, ["/v1/models", "/v1/chat/completions"])

    async def test_error_never_echoes_provider_body(self):
        def refused(req):
            return httpx.Response(401, text="fixture-only")

        async with httpx.AsyncClient(transport=httpx.MockTransport(refused)) as client:
            with patch("freefall.providers._http.client", return_value=client):
                result = await check("probe")
                self.assertIn("鉴权失败", result["error"])
                self.assertNotIn("fixture-only", str(result))


if __name__ == "__main__":
    unittest.main()
