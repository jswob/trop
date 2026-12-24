"""The tests of refcore's ranges by ways (ways.py; L §8.1, E §4.4). Run:  python3 -I -B engine/tools/refcore/tests/ways_test.py"""
import os
import random
import sys
import unittest
from fractions import Fraction as F
from itertools import product

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))

from refcore.ways import Amount, Bounds, Sum, Unknown, limits  # noqa: E402


class PlainSums(unittest.TestCase):

    def test_equal_unknowns_cancel(self):
        b = Bounds()
        b.part('rent', 'cash', 0, 700)
        u = b.at('rent', 'cash', 0, 5)
        self.assertEqual(u, Sum.of(Unknown('rent', 'cash', 0, 5)))
        self.assertEqual((6000 - u) + u, 6000)
        self.assertTrue(((6000 - u) + u).known)
        self.assertEqual(3 * u - u - u, u)
        self.assertEqual(u * 0, 0)
        self.assertEqual(hash(u + 1 - u), hash(Sum(1)))
        self.assertRaises(TypeError, lambda: u * u)
        self.assertRaises(TypeError, lambda: Sum(0.5))

    def test_a_rent_nobody_saw(self):
        """L §5.14.3: 5 300.00 .. 6 000.00."""
        b = Bounds()
        b.part('rent', 'cash', 0, 700)
        self.assertEqual(limits(6000 - b.at('rent', 'cash', 0, 31), b), (5300, 6000))

    def test_it_moves_once(self):
        """Sentence 5: March -400 to 0, April the same, both together too; March less April -400 to 400."""
        b = Bounds()
        b.part('rent', 'cash', 0, 400)
        march = -b.at('rent', 'cash', 0, 'm')
        b.at('rent', 'cash', 0, 'z')
        april = -(b.at('rent', 'cash', 0, 'z') + march)
        self.assertEqual(limits(march, b), (-400, 0))
        self.assertEqual(limits(april, b), (-400, 0))
        self.assertEqual(limits(march + april, b), (-400, 0))
        self.assertEqual(limits(march - april, b), (-400, 400))

    def test_a_missing_amount(self):
        b = Bounds()
        x = b.amount('bill?')
        self.assertEqual(limits(1000 - x, b), (None, 1000))
        self.assertEqual(limits(x, b), (0, None))
        self.assertEqual(limits(x - b.amount('bill?'), b), (0, 0))
        b.part('bill', 'cash', 0, x + 5)
        u = b.at('bill', 'cash', 0, 1)
        self.assertEqual(limits(u, b), (0, None))
        self.assertEqual(limits(x - u, b), (-5, None))
        self.assertEqual(list(x.terms), [Amount('bill?')])

    def test_a_size_below_0_is_refused(self):
        b = Bounds()
        b.part('a', 'cash', 0, 5)
        u = b.at('a', 'cash', 0, 1)
        self.assertRaises(ValueError, b.part, 'b', 'cash', 0, 4 - u)
        b.part('c', 'cash', 0, 5 - u)
        self.assertRaises(ValueError, b.part, 'c', 'cash', 0, 5)
        self.assertRaises(KeyError, limits, Sum.of(Unknown('b', 'cash', 0, 1)), b)

    def test_brute_force(self):
        """Every value tried: parts of whole steps, the later ones' sizes hanging on the earlier ones."""
        rnd = random.Random(1)
        for _ in range(1500):
            b, ways, seen = Bounds(step=1), [{}], []
            for p in range(rnd.randint(1, 3)):
                size = Sum(rnd.randint(0, 3))
                if seen and rnd.random() < .5:
                    u = rnd.choice(seen)
                    size = size + u if rnd.random() < .5 else size + max(at(u, w) for w in ways) - u
                b.part(p, 'x', 0, size)
                n = rnd.randint(1, 3)
                us = [b.at(p, 'x', 0, t) for t in range(n)]
                new = []
                for w in ways:
                    top = int(at(size, w))
                    for v in product(range(top + 1), repeat=n):
                        if all(x <= y for x, y in zip(v, v[1:])):
                            new.append(dict(w, **{str(next(iter(u.terms))): x for u, x in zip(us, v)}))
                ways, seen = new if len(new) < 3000 else rnd.sample(new, 3000), seen + us
                if len(new) >= 3000:
                    break
            else:
                s = sum((rnd.randint(-3, 3) * F(1, rnd.randint(1, 2)) * u for u in seen), Sum(rnd.randint(-5, 5)))
                got = [at(s, w) for w in ways]
                self.assertEqual(limits(s, b), (min(got), max(got)))


def at(s, way):
    return s.const + sum(f * way[str(u)] for u, f in s.terms.items())


if __name__ == '__main__':
    unittest.main()
