import os
from datetime import date

import pytest

from tasks import Priority, TaskList


def test_pending_is_sorted_by_priority():
    """验证待办任务按优先级排序。

    最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
    """
    tasks = TaskList()
    tasks.add("low", Priority.LOW)
    tasks.add("high", Priority.HIGH)
    assert [t.title for t in tasks.pending()] == ["high", "low"]


def test_complete_and_overdue():
    """验证任务完成状态与逾期判定。

    最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
    """
    tasks = TaskList()
    tasks.add("late", Priority.NORMAL, date(2020, 1, 1))
    assert [t.title for t in tasks.overdue(date(2024, 1, 1))] == ["late"]
    tasks.complete("late")
    assert tasks.overdue(date(2024, 1, 1)) == []


@pytest.mark.parametrize(
    ("title", "expected"),
    [("write docs", "write docs"), ("  padded  ", "padded"), ("v1.2 notes", "v1.2 notes")],
)
def test_add_strips_titles(title, expected):
    """验证新增任务时标题首尾空白被去除。

    最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
    """
    assert TaskList().add(title).title == expected


def test_rejects_empty_titles():
    """验证空标题会被拒绝。

    最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
    """
    with pytest.raises(ValueError):
        TaskList().add("   ")


def test_tags():
    """验证按标签筛选任务。

    最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
    """
    tasks = TaskList()
    tasks.add("a", Priority.LOW, None, "x", "y")
    tasks.add("b", Priority.LOW, None, "y")
    assert len(tasks.by_tag("y")) == 2


@pytest.mark.skipif(not os.environ.get("GITIDEA_FAIL"), reason="set GITIDEA_FAIL=1 to run")
def test_intentionally_failing():
    """验证可选开启的故意失败用例路径。

    最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名同步失败开关环境变量。
    """
    # FIXME: wrong on purpose (QA: failing test in the test tree)
    assert len(TaskList()) == 1
