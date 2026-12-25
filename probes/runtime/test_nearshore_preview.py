import unittest

try:
    import numpy as np
    from nearshore_preview import generate
except ModuleNotFoundError as error:
    if error.name not in {"numpy", "scipy", "contourpy", "PIL"} or __name__ == "__main__":
        raise
    raise unittest.SkipTest(f"Offline nearshore probe requires {error.name}") from error


def test_straight():
    x = (np.arange(128) - 63.5) * 8
    z = np.tile(x, (128, 1))
    main = [np.array([[-200., -400.], [-200., 400.]])]
    for sea in (0., 80.):
        lines, ds = generate(z, sea, main)
        assert len(lines) == 1 and max(abs(np.array(ds)-32)) < .1
        assert lines[0][0, 1] > lines[0][-1, 1]
        assert np.allclose(lines[0][:, 0], sea-32)
    assert generate(z, 0, []) == ([], [])


def test_island_and_inland_lake():
    y, x = np.mgrid[-128:128, -128:128]*8
    r = np.hypot(x, y)
    z = np.minimum(600-r, r-240)
    paths, ds = generate(z, 0, [np.array([[800., 0.], [800., 600.]])])
    assert len(paths) == 1 and np.all(np.linalg.norm(paths[0], axis=1) > 625)
    assert max(abs(np.array(ds)-32)) < 2


if __name__ == "__main__":
    test_straight()
    test_island_and_inland_lake()
