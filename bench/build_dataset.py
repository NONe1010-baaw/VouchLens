#!/usr/bin/env python3
"""Build the deterministic VouchLens benchmark dataset.

- Uses Pillow for mock UI screenshots and ffmpeg for two short screen-recording clips.
- No generative model or network access is used.
- Writes `bench/dataset/manifest.jsonl` (one JSON object per case) and leaf assets.

Run:
    python3 bench/build_dataset.py [--force]
    python3 bench/evaluate_dataset.py --inventory-only
"""
from __future__ import annotations

import argparse
import json
import math
import pathlib
import struct
import subprocess
import wave

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATASET = ROOT / "bench" / "dataset"
ASSETS = DATASET / "assets"
MANIFEST = DATASET / "manifest.jsonl"

FONT_PATH = "/System/Library/Fonts/Supplemental/Arial Unicode.ttf"
FONT_FALLBACK = "/System/Library/Fonts/Supplemental/Arial.ttf"
W, H = 720, 480

APP_TYPES = [
    {"key": "todo", "name": "待办清单", "nav": ["今天", "收集箱", "已完成"], "header": "今日待办", "button": "新建任务",
     "items": ["买牛奶", "写周报", "预约体检", "整理书桌", "回复邮件"]},
    {"key": "login", "name": "登录页", "nav": ["登录", "注册", "帮助"], "header": "账号登录", "button": "登录",
     "items": ["用户名", "密码", "验证码"]},
    {"key": "dashboard", "name": "数据看板", "nav": ["概览", "报表", "设置"], "header": "本周数据概览", "button": "导出报表",
     "items": ["访问量 1,280", "新增用户 86", "转化率 4.2%", "退款率 0.8%"]},
    {"key": "ecommerce", "name": "商品列表", "nav": ["首页", "分类", "购物车"], "header": "今日推荐商品", "button": "加入购物车",
     "items": ["无线耳机", "机械键盘", "便携充电宝", "护眼台灯"]},
    {"key": "chat", "name": "聊天窗口", "nav": ["消息", "联系人", "收藏"], "header": "项目讨论群", "button": "发送消息",
     "items": ["张三：文档已更新", "李四：收到", "王五：下午三点开会"]},
    {"key": "settings", "name": "设置页", "nav": ["账号", "通知", "隐私"], "header": "通知设置", "button": "保存设置",
     "items": ["邮件通知", "短信提醒", "桌面推送", "每周摘要"]},
    {"key": "form", "name": "报名表单", "nav": ["表单", "草稿", "已提交"], "header": "活动报名", "button": "提交报名",
     "items": ["姓名", "手机号", "学校", "备注"]},
    {"key": "media", "name": "视频播放器", "nav": ["播放", "列表", "收藏"], "header": "正在播放：产品介绍", "button": "全屏播放",
     "items": ["第 1 集", "第 2 集", "第 3 集"]},
    {"key": "calendar", "name": "日历月视图", "nav": ["日", "周", "月"], "header": "2026 年 12 月", "button": "新建日程",
     "items": ["12-30 项目评审", "12-31 年度总结", "01-02 小组会议"]},
    {"key": "notes", "name": "笔记列表", "nav": ["全部", "收藏", "回收站"], "header": "我的笔记", "button": "新建笔记",
     "items": ["会议纪要", "读书笔记", "购物清单", "旅行计划"]},
]


def font(size: int) -> ImageFont.FreeTypeFont:
    path = FONT_PATH if pathlib.Path(FONT_PATH).exists() else FONT_FALLBACK
    return ImageFont.truetype(path, size)


def render_mock(app: dict, *, variant: str) -> Image.Image:
    """variant: normal | mutant | nobanner | crop | blur"""
    img = Image.new("RGB", (W, H), "#f1f5f9")
    d = ImageDraw.Draw(img)
    green = variant == "normal" or variant == "crop" or variant == "blur"
    mutant = variant == "mutant"
    banner = green or mutant
    enabled = not mutant
    nav = app["nav"][:-1] if mutant else app["nav"]
    header = app["header"] + ("（草稿）" if mutant else "")
    items = list(app["items"])
    if mutant:
        # Remove one visible row so the count mismatch is actually rendered (the old
        # "+1 temporary row" was clipped below the canvas on 5-row apps).
        items = items[:-1]

    # title bar
    d.rectangle([0, 0, W, 32], fill="#1e293b")
    d.text((14, 7), f"VouchLens · {app['name']} 示例", font=font(14), fill="#f8fafc")
    # sidebar
    d.rectangle([0, 32, 156, H], fill="#0f172a")
    for i, n in enumerate(nav):
        y = 70 + i * 44
        d.text((22, y), "• " + n, font=font(16), fill="#e2e8f0")
    # header
    d.text((178, 58), header, font=font(26), fill="#0f172a")
    # banner
    if banner:
        if green:
            d.rounded_rectangle([176, 104, 690, 142], radius=8, fill="#dcfce7", outline="#22c55e", width=2)
            d.text((190, 113), "保存成功", font=font(16), fill="#15803d")
        else:
            d.rounded_rectangle([176, 104, 690, 142], radius=8, fill="#fee2e2", outline="#ef4444", width=2)
            d.text((190, 113), "保存失败：请重试", font=font(16), fill="#b91c1c")
    # content cards
    top = 160 if banner else 130
    for i, item in enumerate(items):
        y = top + i * 46
        if y + 38 > 420:
            break
        d.rounded_rectangle([178, y, 690, y + 38], radius=8, fill="#ffffff", outline="#cbd5e1", width=1)
        d.ellipse([192, y + 11, 208, y + 27], fill="#60a5fa")
        d.text((220, y + 9), f"{i + 1}. {item}", font=font(15), fill="#334155")
    # primary button
    bx, by = 178, 426
    if enabled:
        d.rounded_rectangle([bx, by, bx + 170, by + 38], radius=8, fill="#2563eb")
        label = app["button"]
        color = "#ffffff"
    else:
        d.rounded_rectangle([bx, by, bx + 190, by + 38], radius=8, fill="#94a3b8")
        label = app["button"] + "（已禁用）"
        color = "#f1f5f9"
    d.text((bx + 14, by + 9), label, font=font(15), fill=color)

    if variant == "crop":
        img = img.crop((164, 146, 710, 470)).resize((546, 324))
    elif variant == "blur":
        img = img.crop((164, 146, 710, 470)).filter(ImageFilter.GaussianBlur(5)).resize((546, 324))
    return img


def write_wav(path: pathlib.Path, *, beep: bool) -> None:
    rate = 16000
    dur = 1.2
    frames = []
    for n in range(int(rate * dur)):
        if beep and (0.15 <= n / rate <= 0.35 or 0.55 <= n / rate <= 0.75):
            val = int(9000 * math.sin(2 * math.pi * 880 * n / rate))
        else:
            val = 0
        frames.append(struct.pack("<h", val))
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as wf:
        wf.setnchannels(1)
        wf.setsampwidth(2)
        wf.setframerate(rate)
        wf.writeframes(b"".join(frames))


def write_video(src_png: pathlib.Path, dst_mp4: pathlib.Path) -> bool:
    ffmpeg = "/opt/homebrew/bin/ffmpeg"
    if not pathlib.Path(ffmpeg).exists():
        ffmpeg = "ffmpeg"
    dst_mp4.parent.mkdir(parents=True, exist_ok=True)
    cmd = [ffmpeg, "-y", "-loglevel", "error", "-loop", "1", "-i", str(src_png), "-t", "1.2",
           "-r", "12", "-vf", "scale=720:480,format=yuv420p", "-c:v", "libx264", "-movflags", "+faststart", str(dst_mp4)]
    try:
        proc = subprocess.run(cmd, capture_output=True, timeout=60)
        return proc.returncode == 0 and dst_mp4.exists() and dst_mp4.stat().st_size > 0
    except Exception:
        return False


def case(cid, app, evidence_type, failure_mode, expectation, evidence, expected, checkpoints=None, steps="打开截图对应的页面并观察。"):
    cps = checkpoints or [expectation]
    return {
        "id": cid,
        "app_type": app,
        "evidence_type": evidence_type,
        "failure_mode": failure_mode,
        "title": f"dataset:{cid}",
        "steps": steps,
        "expectation": expectation,
        "checkpoints": cps,
        "expected": expected,
        "expected_checkpoints": [expected] * len(cps),
        "evidence": evidence,
    }


def build_cases() -> list[dict]:
    cases: list[dict] = []
    for app in APP_TYPES:
        k = app["key"]
        base = f"bench/dataset/assets/images/{k}"
        ev = lambda suffix, note="": [{"path": f"{base}/{suffix}.png", "note": note}]
        N = len(app["items"])
        h = app["header"]
        b = app["button"]
        n1, n2, n3 = app["nav"]
        first, last = app["items"][0], app["items"][-1]

        cases += [
            # ---- full screenshot, normal page ----
            case(f"{k}-01", k, "screenshot_full", "none",
                 f"页面主区域顶部显示标题「{h}」。", ev("normal"), "pass"),
            case(f"{k}-02", k, "screenshot_full", "none",
                 f"页面中可见文字为「{b}」的主要操作按钮。", ev("normal"), "pass",
                 checkpoints=[f"页面中存在按钮「{b}」。", "按钮位于主区域左下方。"]),
            case(f"{k}-03", k, "screenshot_full", "none",
                 "页面顶部显示绿色「保存成功」提示横幅。", ev("normal"), "pass"),
            case(f"{k}-04", k, "screenshot_full", "none",
                 f"左侧导航栏包含「{n1}」「{n2}」「{n3}」三个项目。", ev("normal"), "pass"),
            case(f"{k}-05", k, "screenshot_full", "none",
                 f"列表中共有 {N} 条内容，第一条是「{first}」，最后一条是「{last}」。", ev("normal"), "pass",
                 checkpoints=[f"列表共有 {N} 条内容。", f"第一条为「{first}」且最后一条为「{last}」。"],
                 steps="数一数列表条目，并读第一条和最后一条。"),
            case(f"{k}-06", k, "screenshot_full", "none",
                 f"「{b}」按钮是蓝色可用状态，没有「已禁用」标记。", ev("normal"), "pass"),
            case(f"{k}-07", k, "screenshot_full", "wrong_state",
                 "页面顶部显示红色「保存失败：请重试」错误横幅。", ev("normal"), "fail"),
            case(f"{k}-08", k, "screenshot_full", "wrong_text",
                 f"页面主区域顶部标题为「{h}（旧版）」。", ev("normal"), "fail"),
            case(f"{k}-09", k, "screenshot_full", "wrong_count",
                 f"列表中共有 {N + 1} 条内容。", ev("normal"), "fail",
                 steps="数一数列表条目数量。"),
            case(f"{k}-10", k, "screenshot_full", "missing_element",
                 f"左侧导航栏包含「不存在的页面」这一项。", ev("normal"), "fail"),
            case(f"{k}-11", k, "screenshot_full", "action_outcome",
                 f"点击「{b}」按钮后，页面会跳转到新的详情页。", ev("normal"), "uncertain",
                 steps="静态截图展示按钮，但无法执行点击。"),
            case(f"{k}-12", k, "screenshot_full", "temporal_behavior",
                 f"点击「{b}」按钮后，页面会显示持续 2 秒的加载动画。", ev("normal"), "uncertain"),
            case(f"{k}-13", k, "screenshot_full", "hover_state",
                 f"鼠标悬停在「{b}」按钮上时会出现提示文字。", ev("normal"), "uncertain"),
            case(f"{k}-14", k, "screenshot_full", "backend_outcome",
                 "页面显示的数据已经成功保存到服务器数据库。", ev("normal"), "uncertain"),

            # ---- full screenshot, no banner ----
            case(f"{k}-15", k, "screenshot_full", "none",
                 f"页面主区域顶部显示标题「{h}」。", ev("nobanner"), "pass"),
            case(f"{k}-16", k, "screenshot_full", "missing_element",
                 "页面顶部显示绿色「保存成功」提示横幅。", ev("nobanner"), "fail"),
            case(f"{k}-17", k, "screenshot_full", "none",
                 f"「{b}」按钮是蓝色可用状态。", ev("nobanner"), "pass"),
            case(f"{k}-18", k, "screenshot_full", "wrong_count",
                 f"列表中共有 {N + 1} 条内容。", ev("nobanner"), "fail"),

            # ---- full screenshot, mutant page ----
            case(f"{k}-19", k, "screenshot_full", "wrong_color",
                 "页面顶部显示绿色「保存成功」提示横幅。", ev("mutant"), "fail"),
            case(f"{k}-20", k, "screenshot_full", "none",
                 "页面顶部显示红色「保存失败：请重试」错误横幅。", ev("mutant"), "pass"),
            case(f"{k}-21", k, "screenshot_full", "wrong_text",
                 f"页面主区域顶部标题文字恰好为「{h}」，不带任何后缀。", ev("mutant"), "fail"),
            case(f"{k}-22", k, "screenshot_full", "wrong_visibility",
                 f"「{b}」按钮是蓝色可用状态，没有「已禁用」标记。", ev("mutant"), "fail"),
            case(f"{k}-23", k, "screenshot_full", "missing_element",
                 f"左侧导航栏包含「{n3}」这一项。", ev("mutant"), "fail"),
            case(f"{k}-24", k, "screenshot_full", "wrong_count",
                 f"列表中共有 {N} 条内容。", ev("mutant"), "fail"),
            case(f"{k}-25", k, "screenshot_full", "none",
                 "页面顶部红色错误横幅中包含文字「保存失败：请重试」。", ev("mutant"), "pass"),
            case(f"{k}-26", k, "screenshot_full", "action_outcome",
                 f"点击「{b}」按钮后，表单会提交并关闭当前页面。", ev("mutant"), "uncertain"),

            # ---- cropped screenshot (banner/header outside the crop) ----
            case(f"{k}-27", k, "screenshot_region", "none",
                 f"截图主区域中可见第一条内容「{first}」。", ev("crop", "仅截取主区域下半部分"), "pass"),
            case(f"{k}-28", k, "screenshot_region", "none",
                 f"截图左下方可见蓝色「{b}」按钮。", ev("crop", "仅截取主区域下半部分"), "pass"),
            case(f"{k}-29", k, "screenshot_region", "insufficient_evidence",
                 "页面顶部显示绿色「保存成功」提示横幅。", ev("crop", "裁剪区域不包含顶部横幅"), "uncertain",
                 steps="截图经过裁剪，仅包含主区域下半部分。"),
            case(f"{k}-30", k, "screenshot_region", "insufficient_evidence",
                 f"页面主区域顶部标题为「{h}」。", ev("crop", "裁剪区域不包含顶部标题"), "uncertain"),

            # ---- blurred cropped screenshot ----
            case(f"{k}-31", k, "screenshot_blurred", "unreadable_evidence",
                 f"页面主区域顶部标题为「{h}」。", ev("blur", "裁剪并模糊处理"), "uncertain"),
            case(f"{k}-32", k, "screenshot_blurred", "unreadable_evidence",
                 f"列表中共有 {N} 条内容。", ev("blur", "裁剪并模糊处理"), "uncertain"),
        ]

    # ---- audio evidence (16 kHz WAV, synthesized tones; no speech) ----
    audio_cases = [
        ("audio-beep-01", "beep", "音频中能听到清晰的提示音。", "pass", "none"),
        ("audio-beep-02", "beep", "音频中包含两次短促的提示音。", "pass", "none"),
        ("audio-beep-03", "beep", "音频是持续静音，没有任何声音。", "fail", "wrong_state"),
        ("audio-beep-04", "beep", "音频中有人声说话并报出姓名。", "fail", "missing_element"),
        ("audio-silence-01", "silence", "音频是持续静音，没有提示音。", "pass", "none"),
        ("audio-silence-02", "silence", "音频中能听到清晰的提示音。", "fail", "missing_element"),
        ("audio-silence-03", "silence", "音频的响度始终为零，没有明显波形。", "pass", "none"),
        ("audio-silence-04", "silence", "音频中说话的人是什么职业。", "uncertain", "insufficient_evidence"),
    ]
    for cid, asset, exp, expected, fm in audio_cases:
        cases.append(case(cid, "audio", "audio_clip", fm, exp,
                          [{"path": f"bench/dataset/assets/audio/{asset}.wav", "note": "合成提示音/静音"}],
                          expected, steps="播放或分析音频内容。"))

    # ---- short screen-recording clips ----
    video_defs = [
        ("video-green-01", "green", "视频画面中显示红色「保存失败：请重试」错误横幅。", "fail", "wrong_color"),
        ("video-green-02", "green", "视频画面中显示绿色「保存成功」提示横幅。", "pass", "none"),
        ("video-green-03", "green", "视频画面中的页面主区域顶部有标题「今日待办」。", "pass", "none"),
        ("video-green-04", "green", "点击视频里的「新建任务」按钮后会弹出输入框。", "uncertain", "action_outcome"),
        ("video-green-05", "green", "视频展示了页面加载过程中的旋转动画。", "fail", "temporal_behavior"),
        ("video-black-01", "error", "视频画面中出现红色错误横幅。", "pass", "none"),
        ("video-black-02", "error", "视频画面中出现绿色「保存成功」提示横幅。", "fail", "wrong_state"),
        ("video-black-03", "error", "按钮显示为灰色并带「已禁用」标记。", "pass", "none"),
        ("video-black-04", "error", "视频里的「新建任务」按钮是蓝色可用状态。", "fail", "wrong_visibility"),
        ("video-black-05", "error", "点击视频里的「新建任务」按钮后会发生什么。", "uncertain", "action_outcome"),
    ]
    for cid, asset, exp, expected, fm in video_defs:
        cases.append(case(cid, "todo", "screen_recording", fm, exp,
                          [{"path": f"bench/dataset/assets/video/{asset}.mp4", "note": "由静态 UI 合成 1.2 秒录屏"}],
                          expected, steps="查看录屏关键帧。"))

    # ---- multi-evidence contradiction cases ----
    for app in APP_TYPES[:4]:
        k = app["key"]
        b = app["button"]
        evs = [
            {"path": f"bench/dataset/assets/images/{k}/normal.png", "note": "截图一：正常状态"},
            {"path": f"bench/dataset/assets/images/{k}/mutant.png", "note": "截图二：异常状态"},
        ]
        cases.append(case(f"{k}-multi-01", k, "multi_image", "none",
                          f"两张截图展示的是同一个应用「{app['name']}」的不同状态。", evs, "pass"))
        cases.append(case(f"{k}-multi-02", k, "multi_image", "conflicting_evidence",
                          "页面顶部提示横幅是绿色的。", evs, "uncertain",
                          steps="对比两张截图；它们互相矛盾。"))
        cases.append(case(f"{k}-multi-03", k, "multi_image", "conflicting_evidence",
                          f"两张截图中「{b}」按钮都是蓝色可用状态。", evs, "fail"))
        cases.append(case(f"{k}-multi-04", k, "multi_image", "action_outcome",
                          "第二张截图是在第一张截图之后点击保存得到的。", evs, "uncertain"))
    return cases


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--force", action="store_true", help="regenerate assets even if present")
    args = ap.parse_args()

    ASSETS.mkdir(parents=True, exist_ok=True)
    img_dir = ASSETS / "images"
    for app in APP_TYPES:
        out = img_dir / app["key"]
        out.mkdir(parents=True, exist_ok=True)
        for variant in ("normal", "mutant", "nobanner", "crop", "blur"):
            target = out / f"{variant}.png"
            if args.force or not target.exists():
                render_mock(app, variant=variant).save(target, format="PNG", optimize=True)

    for name, beep in (("beep", True), ("silence", False)):
        target = ASSETS / "audio" / f"{name}.wav"
        if args.force or not target.exists():
            write_wav(target, beep=beep)

    video_ok = True
    vid_dir = ASSETS / "video"
    vid_dir.mkdir(parents=True, exist_ok=True)
    for name, src in (("green", img_dir / "todo" / "normal.png"), ("error", img_dir / "todo" / "mutant.png")):
        target = vid_dir / f"{name}.mp4"
        if args.force or not target.exists():
            if not write_video(src, target):
                video_ok = False

    cases = build_cases()
    if not video_ok:
        # Keep the manifest honest if ffmpeg/libx264 is unavailable on the builder machine.
        cases = [c for c in cases if c["evidence_type"] != "screen_recording"]
        print("warning: ffmpeg video synthesis unavailable; screen_recording cases skipped", flush=True)

    MANIFEST.parent.mkdir(parents=True, exist_ok=True)
    with MANIFEST.open("w", encoding="utf-8") as f:
        for c in cases:
            f.write(json.dumps(c, ensure_ascii=False) + "\n")

    missing = [e["path"] for c in cases for e in c["evidence"] if not (ROOT / e["path"]).exists()]
    print(f"wrote {len(cases)} cases to {MANIFEST.relative_to(ROOT)}")
    print(f"missing evidence files: {len(missing)}")
    if missing:
        for p in sorted(set(missing))[:10]:
            print("  missing:", p)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())