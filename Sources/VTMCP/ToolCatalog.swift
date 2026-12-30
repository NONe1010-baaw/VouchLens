import Foundation

/// MCP 工具定义（9 个，固定顺序）。纯 Foundation，供 App 内服务器与 stdio 桥共用。
public enum ToolCatalog {
    public static let toolNames: [String] = [
        "vouchlens_status",
        "vouchlens_judge",
        "vouchlens_run_wait",
        "vouchlens_run_get",
        "vouchlens_run_cancel",
        "vouchlens_history_list",
        "vouchlens_report_get",
        "vouchlens_models_list",
        "vouchlens_models_download"
    ]

    private static let judgementProps = """
    "runId":{"type":"string"},
    "status":{"type":"string","enum":["queued","running","completed","failed","cancelled"]},
    "verdict":{"type":["string","null"],"enum":["pass","fail","uncertain",null]},
    "summary":{"type":"object","properties":{"passed":{"type":"integer"},"failed":{"type":"integer"},"uncertain":{"type":"integer"},"total":{"type":"integer"}}},
    "headline":{"type":["string","null"]},
    "title":{"type":["string","null"]},
    "source":{"type":"string","enum":["ui","mcp"]},
    "client":{"type":["string","null"]},
    "checkpoints":{"type":"array","items":{"type":"object","properties":{
      "index":{"type":"integer"},"name":{"type":"string"},"verdict":{"type":"string","enum":["pass","fail","uncertain"]},
      "confidence":{"type":["number","null"]},"reason":{"type":"string"},"evidence":{"type":"array","items":{"type":"string"}},
      "attempts":{"type":"integer"},"raw":{"type":"string"}}}},
    "evidence":{"type":"array","items":{"type":"object","properties":{
      "id":{"type":"string"},"kind":{"type":"string"},"label":{"type":"string"},"timeSec":{"type":["number","null"]},
      "path":{"type":["string","null"]},"detail":{"type":["string","null"]}}}},
    "model":{"type":"object","properties":{"id":{"type":"string"},"displayName":{"type":"string"}}},
    "durationSec":{"type":["number","null"]},
    "createdAt":{"type":"string"},
    "reportPath":{"type":["string","null"]},
    "next":{"type":"object","properties":{"tool":{"type":"string"},"arguments":{"type":"object"}}}
    """

    private static let judgementSchema = "{ \"type\":\"object\", \"properties\": {" + judgementProps + "} }"

    private static let evidenceInput = """
    {"type":"array","maxItems":12,"description":"证据文件列表（本机绝对路径）","items":{
      "type":"object","required":["path"],"properties":{
        "path":{"type":"string","description":"本机绝对路径：图片 / 音频 / 视频"},
        "note":{"type":"string","description":"这条证据的说明（可选）"}}}}
    """

    private static let modelEnum = "[\"qwen3-vl-4b\",\"lfm3-omni-2b\",\"qwen3.5-4b\"]"

    public static let tools: [[String: Any]] = [
        make(
            name: "vouchlens_status",
            title: "VouchLens 状态",
            description: "查看 VouchLens 当前状态：引擎是否就绪、各模型是否已下载、权限状态、正在运行的判定。只读、无副作用、不弹窗；调用其它工具前建议先调它确认可用模型与忙碌状态。",
            inputSchema: """
            {"type":"object","properties":{}}
            """,
            outputSchema: """
            {"type":"object","properties":{
              "appVersion":{"type":"string"},"platform":{"type":"string"},
              "engine":{"type":"object","properties":{"state":{"type":"string","enum":["ready","starting","idle"]},"modelId":{"type":["string","null"]},"port":{"type":"integer"}}},
              "activeRun":{"type":["object","null"]},
              "models":{"type":"array","items":{"type":"object","properties":{
                "id":{"type":"string"},"displayName":{"type":"string"},"params":{"type":"string"},
                "capabilities":{"type":"array","items":{"type":"string"}},"available":{"type":"boolean"},
                "missingBytes":{"type":"integer"},"download":{"type":["object","null"]}}}},
              "permissions":{"type":"object","properties":{"microphone":{"type":"string"},"screenRecording":{"type":"string"},"accessibility":{"type":"string"}}},
              "mcp":{"type":"object","properties":{"httpPort":{"type":"integer"},"stdio":{"type":"string"}}}
            }}
            """,
            annotations: ["title": "VouchLens 状态", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_judge",
            title: "发起判定",
            description: "对一次软件测试做多模态判定：按期望结果逐检查点给出 通过/不通过/存疑，并给出理由与证据。传入期望结果与证据文件绝对路径（图片/音频/视频），用本机 ≤4B 模型判定。默认同步等 20 秒；排队或未完成会返回 runId，用 vouchlens_run_wait 继续等。",
            inputSchema: """
            {"type":"object","required":["expectation"],"additionalProperties":false,"properties":{
              "title":{"type":"string","maxLength":120,"description":"这次判定的名字（可选）"},
              "expectation":{"type":"string","minLength":1,"maxLength":4000,"description":"期望结果（判定依据，必填）。可写多条（编号或分行），会自动拆成检查点"},
              "steps":{"type":"string","maxLength":4000,"description":"操作步骤或补充上下文（可选）"},
              "checkpoints":{"type":"array","maxItems":12,"items":{"type":"string"},"description":"可选：自己列检查点；不传则由 VouchLens 从期望结果拆"},
              "evidence":\(evidenceInput),
              "model":{"type":"string","enum":\(modelEnum),"description":"不传用设置里的默认模型。看图/截图优先 qwen3-vl-4b（视觉最准）；音频、带声音的录屏优先 lfm3-omni-2b；小字、截断这类界面细节先用 ffmpeg 裁剪该区域放大再当证据"},
              "wait_seconds":{"type":"number","minimum":0,"maximum":50,"default":20,"description":"最多同步等多少秒；超时返回 running 和 next 提示"}
            }}
            """,
            outputSchema: judgementSchema,
            annotations: ["title": "发起判定", "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_run_wait",
            title: "等待判定",
            description: "阻塞等待某个 runId 的判定完成或超时（最多 55 秒，默认 30）。返回与 vouchlens_judge 完成时相同的 JudgementResult；未完成时再调一次继续等。",
            inputSchema: """
            {"type":"object","required":["runId"],"additionalProperties":false,"properties":{
              "runId":{"type":"string"},
              "wait_seconds":{"type":"number","minimum":0,"maximum":55,"default":30}
            }}
            """,
            outputSchema: judgementSchema,
            annotations: ["title": "等待判定", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_run_get",
            title: "查看判定",
            description: "按 runId 立即查看一次判定（排队中/运行中/已完成/失败/已取消均可，也可查历史里界面手动跑的）。include_raw=true 时每个检查点附带模型原始输出。",
            inputSchema: """
            {"type":"object","required":["runId"],"additionalProperties":false,"properties":{
              "runId":{"type":"string"},
              "include_raw":{"type":"boolean","default":false}
            }}
            """,
            outputSchema: judgementSchema,
            annotations: ["title": "查看判定", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_run_cancel",
            title: "取消判定",
            description: "取消一个排队中或运行中的判定（与界面「取消」同一套：断开请求，必要时停引擎）。已完成/失败/已取消的返回 not_running，不会改动。",
            inputSchema: """
            {"type":"object","required":["runId"],"additionalProperties":false,"properties":{"runId":{"type":"string"}}}
            """,
            outputSchema: """
            {"type":"object","properties":{"runId":{"type":"string"},"status":{"type":"string","enum":["cancelling","cancelled","not_running"]}}}
            """,
            annotations: ["title": "取消判定", "readOnlyHint": false, "destructiveHint": true, "idempotentHint": true, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_history_list",
            title: "判定记录列表",
            description: "分页列出历史判定记录（新的在前）。可按 verdict、model、source、since 过滤。",
            inputSchema: """
            {"type":"object","additionalProperties":false,"properties":{
              "limit":{"type":"integer","default":20,"minimum":1,"maximum":100},
              "offset":{"type":"integer","default":0,"minimum":0},
              "verdict":{"type":"string","enum":["pass","fail","uncertain"]},
              "model":{"type":"string", "description":"模型 id，如 qwen3-vl-4b"},
              "source":{"type":"string","enum":["ui","mcp"]},
              "since":{"type":"string","description":"ISO-8601 时间，只返回该时间之后的记录"}
            }}
            """,
            outputSchema: """
            {"type":"object","properties":{
              "total":{"type":"integer"},"limit":{"type":"integer"},"offset":{"type":"integer"},
              "items":{"type":"array","items":{"type":"object","properties":{
                "runId":{"type":"string"},"title":{"type":"string"},"verdict":{"type":"string"},"modelId":{"type":"string"},
                "createdAt":{"type":"string"},"durationSec":{"type":"number"},"source":{"type":"string"},"client":{"type":["string","null"]},
                "headline":{"type":"string"},"reportPath":{"type":["string","null"]},
                "summary":{"type":"object","properties":{"passed":{"type":"integer"},"failed":{"type":"integer"},"uncertain":{"type":"integer"},"total":{"type":"integer"}}}
              }}}
            }}
            """,
            annotations: ["title": "判定记录列表", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_report_get",
            title: "获取报告",
            description: "获取某次判定的完整报告。format=markdown（默认）返回 report.md 原文；format=json 返回完整结构化判定结果（含原始输出）。",
            inputSchema: """
            {"type":"object","required":["runId"],"additionalProperties":false,"properties":{
              "runId":{"type":"string"},
              "format":{"type":"string","enum":["markdown","json"],"default":"markdown"}
            }}
            """,
            outputSchema: """
            {"type":"object","properties":{
              "runId":{"type":"string"},"format":{"type":"string"},"path":{"type":["string","null"]},"bytes":{"type":"integer"}
            }}
            """,
            annotations: ["title": "获取报告", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_models_list",
            title: "模型列表",
            description: "列出本机判定模型：是否已下载/就绪、文件字节数、能力（text/image/audio/video）、许可、仓库、下载进度。",
            inputSchema: """
            {"type":"object","properties":{}}
            """,
            outputSchema: """
            {"type":"object","properties":{
              "modelsRoot":{"type":"string"},"linkFile":{"type":["string","null"]},
              "activeDownloadModelId":{"type":["string","null"]},
              "models":{"type":"array","items":{"type":"object","properties":{
                "id":{"type":"string"},"displayName":{"type":"string"},"params":{"type":"string"},"quant":{"type":["string","null"]},
                "capabilities":{"type":"array","items":{"type":"string"}},"license":{"type":["string","null"]},"repo":{"type":["string","null"]},
                "totalBytes":{"type":"integer"},"available":{"type":"boolean"},"missingBytes":{"type":"integer"},"downloadable":{"type":"boolean"},
                "files":{"type":"array","items":{"type":"object","properties":{"path":{"type":"string"},"role":{"type":["string","null"]},
                  "bytes":{"type":"integer"},"present":{"type":"boolean"},"sizeOK":{"type":"boolean"}}}},
                "download":{"type":["object","null"]}
              }}}
            }}
            """,
            annotations: ["title": "模型列表", "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false]
        ),
        make(
            name: "vouchlens_models_download",
            title: "下载模型",
            description: "按 Resources/model_link.json 里的链接下载指定模型（断点续传，完成后校验字节数 + SHA-256，失败自动换下一个源）。已就绪直接返回 ready；正在下返回同一进度；别的模型正在下返回 download_in_progress。进度可用 vouchlens_models_list 轮询。",
            inputSchema: """
            {"type":"object","required":["modelId"],"additionalProperties":false,"properties":{
              "modelId":{"type":"string","description":"如 qwen3-vl-4b / lfm3-omni-2b（见 vouchlens_models_list）"}
            }}
            """,
            outputSchema: """
            {"type":"object","properties":{
              "modelId":{"type":"string"},"state":{"type":"string","enum":["downloading","verifying","ready","failed"]},
              "fileIndex":{"type":"integer"},"fileCount":{"type":"integer"},"currentFile":{"type":"string"},
              "downloadedBytes":{"type":"integer"},"totalBytes":{"type":"integer"},"percent":{"type":"number"},
              "speedBps":{"type":"number"},"error":{"type":["string","null"]}
            }}
            """,
            annotations: ["title": "下载模型", "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true]
        )
    ]

    private static func make(name: String, title: String, description: String, inputSchema: String, outputSchema: String, annotations: [String: Any]) -> [String: Any] {
        var d: [String: Any] = [
            "name": name,
            "title": title,
            "description": description,
            "annotations": annotations
        ]
        d["inputSchema"] = parseObject(inputSchema) ?? ["type": "object"]
        d["outputSchema"] = parseObject(outputSchema)
        return d
    }

    public static func parseObject(_ json: String) -> [String: Any]? {
        guard let data = json.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }
}