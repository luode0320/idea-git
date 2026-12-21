import os
import unittest

from inventory.stock import OutOfStock, Stock


class StockTests(unittest.TestCase):
    def setUp(self):
        """初始化库存测试数据。

        [参数] 无。
        [返回] 无。
        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        self.stock = Stock()
        self.stock.add("apple", 3)

    def test_add(self):
        """验证增加库存后数量累加。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        self.stock.add("apple", 2)
        self.assertEqual(self.stock.count("apple"), 5)

    def test_take(self):
        """验证取出一件库存后数量递减。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        print("taking one apple")
        self.assertEqual(self.stock.take("apple"), 2)

    def test_take_too_many(self):
        """验证取出超过库存数量时抛出异常。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        with self.assertRaises(OutOfStock):
            self.stock.take("apple", 4)

    def test_rejects_bad_quantities(self):
        """验证非正数量被拒绝。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        for quantity in (0, -1, -5):
            with self.subTest(quantity=quantity):
                with self.assertRaises(ValueError):
                    self.stock.add("pear", quantity)

    @unittest.skip("FIXME: low-stock report not written yet")
    def test_low_stock_report(self):
        """占位验证低库存报告功能。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        pass

    @unittest.expectedFailure
    def test_negative_total(self):
        """验证库存总数为负时按预期失败。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        self.assertLess(self.stock.total(), 0)

    @unittest.skipUnless(os.environ.get("GITIDEA_FAIL"), "set GITIDEA_FAIL=1 to run")
    def test_failing(self):
        """验证可选开启的故意失败用例路径。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名同步失败开关环境变量。
        """
        self.assertEqual(self.stock.count("apple"), 4)
