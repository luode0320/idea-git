import os
import unittest

from django.test import SimpleTestCase
from django.urls import reverse


class ProductPagesTests(SimpleTestCase):
    def test_lists_every_product(self):
        """验证产品列表页展示全部商品。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        response = self.client.get(reverse("shop:products"))
        self.assertContains(response, "Espresso")
        self.assertContains(response, "Cornetto")
        self.assertContains(response, "€1.60")

    def test_unknown_product_is_not_found(self):
        """验证未知商品页面返回 404。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名补充函数头元信息。
        """
        response = self.client.get(reverse("shop:product", args=["tea"]))
        self.assertEqual(response.status_code, 404)

    @unittest.skipUnless(os.environ.get("GITIDEA_FAIL"), "opt-in failing test")
    def test_intentionally_failing(self):
        """验证可选开启的故意失败用例路径。

        最近修改时间：2026-12-21 01:50:00；随 GitIDEA 改名同步失败开关环境变量。
        """
        # FIXME: the opt-in failing test, for the test runner's failure views.
        self.assertContains(self.client.get(reverse("shop:products")), "Tea")
