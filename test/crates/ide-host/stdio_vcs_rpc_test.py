#!/usr/bin/env python3
"""真实 gitidea-server stdio RPC 回归；运行前执行 cargo build -p ide-host --bin gitidea-server。"""
import json
import os
from pathlib import Path
import select
import subprocess
import tempfile
import time
import unittest

ROOT = Path(__file__).resolve().parents[3]
SERVER = ROOT / "target/debug/gitidea-server"


def git(repo, *args):
    """
    [参数] repo: 仓库目录；*args: 传给 git 的参数。
    [返回] str：git 标准输出（去除首尾空白）；失败时抛出异常。
    最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
    """
    env = os.environ.copy()
    env.update({"GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
                "GIT_TERMINAL_PROMPT": "0"})
    result = subprocess.run(["git", *args], cwd=repo, check=True, text=True, env=env,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    return result.stdout.strip()


class Rpc:
    def __init__(self, home):
        """
        [参数] home: 临时 HOME/服务端数据目录根。
        [返回] 无；初始化一个可收发 Content-Length JSON-RPC 的服务端子进程。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        env = os.environ.copy()
        env.update({"HOME": str(home), "XDG_CONFIG_HOME": str(home / "xdg"),
                    "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
                    "GIT_TERMINAL_PROMPT": "0"})
        self.proc = subprocess.Popen([str(SERVER), "--stdio", "--home", str(home / "server")],
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.DEVNULL, env=env, bufsize=0)
        self.id = 0
        self.buffer = b""

    def request(self, method, params):
        """
        [参数] method: JSON-RPC 方法名；params: 方法参数对象。
        [返回] dict：匹配 request_id 的响应；等待超过 60 秒时抛出 TimeoutError。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        self.id += 1
        request_id = self.id
        body = json.dumps({"jsonrpc": "2.0", "id": request_id, "method": method,
                           "params": params}).encode()
        self.proc.stdin.write(f"Content-Length: {len(body)}\r\n\r\n".encode() + body)
        deadline = time.monotonic() + 60
        while True:
            while b"\r\n\r\n" not in self.buffer:
                self.read_more(deadline)
            header, rest = self.buffer.split(b"\r\n\r\n", 1)
            length = next(int(line.split(b":", 1)[1]) for line in header.split(b"\r\n")
                          if line.lower().startswith(b"content-length:"))
            self.buffer = rest
            while len(self.buffer) < length:
                self.read_more(deadline)
            payload, self.buffer = self.buffer[:length], self.buffer[length:]
            response = json.loads(payload)
            if response.get("id") == request_id:
                return response

    def read_more(self, deadline):
        """
        [参数] deadline: 本次响应的绝对截止时间（monotonic 秒）。
        [返回] 无；从 stdout 读取最多 64 KiB 追加到缓冲区。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        timeout = deadline - time.monotonic()
        if timeout <= 0 or not select.select([self.proc.stdout], [], [], timeout)[0]:
            raise TimeoutError("等待服务端 RPC 响应超时")
        data = os.read(self.proc.stdout.fileno(), 65536)
        if not data:
            raise RuntimeError(f"服务端退出: {self.proc.poll()}")
        self.buffer += data

    def call(self, cmd, **args):
        """
        [参数] cmd: 宿主命令名；**args: 命令参数。
        [返回] 解析后的命令 result；宿主返回 error 时抛出 AssertionError。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        result = self.request("invoke", {"window": "main", "cmd": cmd, "args": args})
        if "error" in result:
            raise AssertionError(f"{cmd}: {result['error']}")
        return result["result"]

    def close(self):
        """
        [参数] 无。
        [返回] 无；关闭 stdin 并等待或终止服务端进程，释放 stdio 管道。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        self.proc.stdin.close()
        try:
            self.proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.proc.terminate()
            self.proc.wait(timeout=10)
        self.proc.stdout.close()


class StdioVcsTest(unittest.TestCase):
    def setUp(self):
        """
        [参数] 无。
        [返回] 无；创建临时 Git 仓库、启动服务端并信任/打开项目。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        self.temp = tempfile.TemporaryDirectory(prefix="stdio-vcs-", dir=Path(__file__).parent)
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.root = self.base / "project"
        self.root.mkdir()
        git(self.root, "init", "-q", "-b", "main")
        for key, value in [("user.name", "RPC Test"), ("user.email", "rpc@example.invalid"),
                           ("commit.gpgsign", "false")]:
            git(self.root, "config", key, value)
        (self.root / "base.txt").write_text("base\n", encoding="utf-8")
        git(self.root, "add", ".")
        git(self.root, "commit", "-qm", "base")
        self.rpc = Rpc(self.base)
        self.addCleanup(self.rpc.close)
        info = self.rpc.request("initialize", {"version": 5, "client": "integration-test"})
        self.assertEqual(info["result"]["protocol"], 5)
        self.rpc.call("project_trust_set", path=str(self.root), trusted=True, folder=False)
        self.rpc.call("open_project", path=str(self.root))
        for _ in range(100):
            if self.rpc.call("vcs_roots"):
                break
            time.sleep(0.05)
        else:
            self.fail("项目仓库未被发现")

    def operation(self, op, request=1):
        """
        [参数] op: VCS 操作对象；request: 取消/通道请求号。
        [返回] 宿主 vcs_operation 的 result。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        return self.rpc.call("vcs_operation", repo=None, request=request, op=op,
                             onOutput={"$channel": request})

    def test_cherry_pick_local_changes_and_smart_restore(self):
        """
        [参数] 无。
        [返回] 无；断言本地改动阻塞普通 cherry-pick，而智能恢复保留改动并完成提交。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        git(self.root, "switch", "-qc", "source")
        (self.root / "picked.txt").write_text("picked\n", encoding="utf-8")
        git(self.root, "add", ".")
        git(self.root, "commit", "-qm", "picked commit")
        source = git(self.root, "rev-parse", "HEAD")
        git(self.root, "switch", "-q", "main")
        (self.root / "base.txt").write_text("local staged\n", encoding="utf-8")
        git(self.root, "add", "base.txt")
        before = git(self.root, "rev-parse", "HEAD")
        op = {"op": "cherryPick", "commits": [source], "recordOrigin": True, "smart": False}
        blocked = self.operation(op)
        self.assertIn("base.txt", blocked["localChanges"]["files"])
        self.assertEqual(git(self.root, "rev-parse", "HEAD"), before)
        self.assertEqual(git(self.root, "diff", "--cached", "--name-only"), "base.txt")
        op["smart"] = True
        self.assertIsNone(self.operation(op, 2))
        self.assertEqual((self.root / "picked.txt").read_text(encoding="utf-8"), "picked\n")
        self.assertEqual((self.root / "base.txt").read_text(encoding="utf-8"), "local staged\n")
        self.assertEqual(git(self.root, "diff", "--cached", "--name-only"), "base.txt")
        self.assertIn(source, git(self.root, "log", "-1", "--format=%B"))
        self.assertEqual(git(self.root, "rev-parse", "HEAD^"), before)

    def test_pull_replay_rpc_stale_snapshot_and_success(self):
        """
        [参数] 无。
        [返回] 无；断言过期快照被拒绝且成功重放后历史与本地改动正确。
        最近修改时间：2026-12-30 20:00:00 新增真实 gitidea-server stdio RPC 回归脚本。
        """
        remote = self.base / "remote.git"
        git(self.root, "init", "--bare", "-q", str(remote))
        git(self.root, "remote", "add", "origin", str(remote))
        git(self.root, "push", "-qu", "origin", "main")
        git(self.root, "switch", "-qc", "upstream-work")
        (self.root / "upstream.txt").write_text("upstream\n", encoding="utf-8")
        git(self.root, "add", ".")
        git(self.root, "commit", "-qm", "upstream commit")
        upstream = git(self.root, "rev-parse", "HEAD")
        git(self.root, "push", "-q", "origin", "HEAD:refs/heads/main")
        git(self.root, "switch", "-q", "main")
        (self.root / "local.txt").write_text("local\n", encoding="utf-8")
        git(self.root, "add", ".")
        git(self.root, "commit", "-qm", "local commit")
        original = git(self.root, "rev-parse", "HEAD")
        self.rpc.call("vcs_remote", repo=None, request=10,
                      op={"op": "fetchRemote", "remote": "origin", "report": False},
                      onOutput={"$channel": 10}, shelfBatch=None)
        self.assertEqual(git(self.root, "rev-parse", "origin/main"), upstream)
        snapshot = self.rpc.call("vcs_pull_replay_snapshot", repo=None)
        self.assertEqual((snapshot["inspection"]["ahead"], snapshot["inspection"]["behind"]), (1, 1))
        (self.root / "base.txt").write_text("changed after snapshot\n", encoding="utf-8")
        stale = self.rpc.request("invoke", {"window": "main", "cmd": "vcs_pull_replay_start", "args": {
            "repo": None, "request": 11, "snapshot": snapshot, "confirmed": True,
            "onOutput": {"$channel": 11}}})
        self.assertIn("error", stale)
        self.assertEqual(git(self.root, "rev-parse", "HEAD"), original)
        self.assertEqual((self.root / "base.txt").read_text(encoding="utf-8"), "changed after snapshot\n")
        snapshot = self.rpc.call("vcs_pull_replay_snapshot", repo=None)
        result = self.rpc.call("vcs_pull_replay_start", repo=None, request=12, snapshot=snapshot,
                               confirmed=True, onOutput={"$channel": 12})
        self.assertEqual(result["kind"], "completed")
        self.assertEqual(git(self.root, "rev-parse", "HEAD^"), upstream)
        self.assertEqual(git(self.root, "rev-parse", "origin/main"), upstream)
        self.assertEqual((self.root / "local.txt").read_text(encoding="utf-8"), "local\n")
        self.assertEqual((self.root / "upstream.txt").read_text(encoding="utf-8"), "upstream\n")
        self.assertEqual((self.root / "base.txt").read_text(encoding="utf-8"), "changed after snapshot\n")
        self.assertIsNone(self.rpc.call("vcs_pull_replay_state", repo=None))
        self.assertEqual(git(self.root, "for-each-ref", "refs/gitidea/pull-replay"), "")


if __name__ == "__main__":
    unittest.main(verbosity=2)
