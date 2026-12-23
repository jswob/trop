"""A generic syntax-tree node: a kind and named fields."""


class Node:
    def __init__(self, k, loc=None, **kw):
        self.k = k
        self.loc = loc
        self.__dict__.update(kw)

    def get(self, name, default=None):
        return self.__dict__.get(name, default)

    def __repr__(self):
        fields = ', '.join('%s=%r' % (a, b) for a, b in self.__dict__.items()
                           if a not in ('k', 'loc') and not a.startswith('_'))
        return '%s(%s)' % (self.k, fields)


def walk(node):
    """Yield every Node reachable from node (pre-order)."""
    stack = [node]
    while stack:
        n = stack.pop()
        if isinstance(n, Node):
            yield n
            for a, b in list(n.__dict__.items()):
                if a in ('loc',) or a.startswith('_'):
                    continue
                if isinstance(b, (Node, list, tuple)):
                    stack.append(b)
        elif isinstance(n, (list, tuple)):
            for x in reversed(n):
                if isinstance(x, (Node, list, tuple)):
                    stack.append(x)


def names_var(n, keys):
    """Whether an expression names one of the variables keys."""
    return bool(keys) and any(getattr(x, '_r', None) is not None and x._r[0] == 'var' and x._r[1] in keys or
                              isinstance(x.get('proj'), dict) and names_var(list(x.proj.values()), keys)
                              for x in walk(n))


PLAIN = frozenset(('num', 'neg', 'date', 'month', 'quarter', 'year', 'str', 'bool', 'key', 'star', 'paren', 'cmp', 'and',
                   'or', 'not', 'in', 'list'))


# the built-ins whose value follows from their arguments alone; an aggregate, a balance, a reading and what reads a table,
# a lifespan or a row's day aren't (tally 2.3.2, ruling 81)
WORLDLESS = frozenset('''pos round min max abs pow exp ln sqrt periodic factor accrue dcf minor unit overlap_days age
    age_months window is_business add_business last_business schedule days_between add_days add_months add_years start_of
    end_of year_of quarter_of month_of day_of weekday'''.split())


def reads_nothing(n):
    """Whether an expression holds literals, keys, arithmetic and the built-ins of WORLDLESS alone: it says the same in
    every world."""
    return all(x.k in PLAIN or x.k in ('bin', 'if', 'to', 'never', 'none', 'cur') or
               x.k == 'call' and x.name in WORLDLESS and tuple(x.get('_r') or ())[:1] == ('builtin',) or
               x.k == 'name' and x.get('_r') is not None and x._r[0] in ('var', 'key', 'keylit', 'unit', 'code')
               for x in walk(n))


def names_keys_alone(n):
    """Whether an expression, or a pin's keys and value, holds literals and keys alone: it reads no fact, so no law date
    and no cut."""
    parts = [n] if n.k != 'pin' else [n.value] + list(n.target.keys or () if n.get('target') is not None else ())
    return all(x.k in PLAIN or x.k == 'name' and x.get('_r') is not None and x._r[0] in ('var', 'key', 'keylit')
               for e in parts for x in walk(e))
