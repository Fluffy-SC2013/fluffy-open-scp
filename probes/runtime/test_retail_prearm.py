import unittest
from pathlib import Path
from unittest.mock import Mock
from retail_prearm import wait_for_game


class TestPrearm(unittest.TestCase):
    def test_foreground_identity_and_one_shot(self):
        api = Mock()
        api.triggered.return_value = True
        api.foreground.side_effect = [None, (1, 2, Path('other.exe')), (3, 4, Path('game.exe'))]
        self.assertEqual(wait_for_game('game.exe', api=api), (3, 4))
        api.unregister.assert_called_once()

    def test_timeout_releases_shortcut(self):
        api = Mock()
        with self.assertRaises(TimeoutError):
            wait_for_game('game.exe', 0, api=api)
        api.unregister.assert_called_once()
        api.foreground.assert_not_called()
