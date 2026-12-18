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

    def test_document_formats(self):
        from freefall.desktop_workflow import extract
        from zipfile import ZipFile

        def package(files):
            out = io.BytesIO()
            with ZipFile(out, "w") as archive:
                for k, value in files.items():
                    archive.writestr(k, value)
            return base64.b64encode(out.getvalue())

        for kind, codec in (("txt", "gb18030"), ("md", "utf-8-sig")):
            self.assertEqual(extract(kind, base64.b64encode("步骤".encode(codec))), "步骤")
        doc = package({
            "word/document.xml": '<w:document xmlns:w="word"><w:p><w:r><w:t>打开</w:t><w:t>文件</w:t>'
            '</w:r></w:p><w:p><w:r><w:t>检查</w:t></w:r></w:p></w:document>'
        })
        self.assertEqual(extract("docx", doc), "打开文件\n检查")
        sheet = package({
            "xl/workbook.xml": '<workbook xmlns:r="rel"><sheets><sheet r:id="one"/></sheets></workbook>',
            "xl/_rels/workbook.xml.rels": '<Relationships><Rel Id="one" Target="worksheets/sheet1.xml"/></Relationships>',
            "xl/sharedStrings.xml": '<sst><si><t>查询</t></si></sst>',
            "xl/worksheets/sheet1.xml": '<worksheet><sheetData><row><c t="s"><v>0</v></c><c><v>1</v></c></row>'
            '<row><c t="inlineStr"><is><t>检查</t></is></c></row></sheetData></worksheet>'
        })
        self.assertEqual(extract("xlsx", sheet), "查询 | 1\n检查")

    def test_text_pdf(self):
        try:
            from pypdf import PdfWriter
            from pypdf.generic import DecodedStreamObject, DictionaryObject, NameObject
        except ImportError:
            self.skipTest("Install desktop document requirements for PDF test")
        from freefall.desktop_workflow import extract

        writer = PdfWriter()
        page = writer.add_blank_page(width=300, height=200)
        font = DictionaryObject({NameObject("/Type"): NameObject("/Font"),
                                 NameObject("/Subtype"): NameObject("/Type1"),
                                 NameObject("/BaseFont"): NameObject("/Helvetica")})
        page[NameObject("/Resources")] = DictionaryObject({
            NameObject("/Font"): DictionaryObject({NameObject("/F1"): font})})
        stream = DecodedStreamObject()
        stream.set_data(b"BT /F1 12 Tf 20 150 Td (Check results) Tj ET")
        page[NameObject("/Contents")] = stream
        doc = io.BytesIO()
        writer.write(doc)
        self.assertEqual(extract("pdf", base64.b64encode(doc.getvalue())), "Check results")

    async def test_workflow_plan_and_verdict(self):
        from freefall.desktop_workflow import parse_plan, prepare, verify_step, WorkflowError
        from freefall.providers import Frame

        for bad in ("[]", "not json", '["ok",null]', '["truncated"', json.dumps(["step"] * 201)):
            with self.assertRaises(WorkflowError):
                parse_plan(bad)
        self.assertIn("error", await prepare({"kind": "docx", "data": "invalid"}))
        answers = iter(['["查询","检查"]', "CHECK", "PASS", "PASS then click"])
        requests = []

        def handle(req):
            requests.append(json.loads(req.content))
            msg = {"choices": [{"delta": {"content": next(answers)}}]}
            return httpx.Response(200, text="data: " + json.dumps(msg) + "\n\ndata: [DONE]\n\n")

        cfg = desktop_config()
        async with httpx.AsyncClient(transport=httpx.MockTransport(handle)) as client:
            with patch("freefall.providers._http.client", return_value=client):
                self.assertEqual(await prepare({"text": "查询并检查"}, cfg), {"steps": ["查询", "检查"]})
                self.assertNotIn("image_url", json.dumps(requests[0]))
                self.assertFalse(await verify_step(cfg, "检查", "结果", None))
                for expected in (False, True, False):
                    self.assertEqual(await verify_step(cfg, "检查", "结果", Frame(b"local", 10, 10, 0)), expected)
                    self.assertIn("image_url", json.dumps(requests[-1]))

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
