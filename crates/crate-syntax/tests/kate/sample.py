"""Module docs."""
import os
from sys import path as p

@decorator
class Foo(Base):
    """Class docs."""
    COUNT = 10

    def __init__(self, name: str = "x") -> None:
        self.name = f"hi {name}"
        super().__init__()

    async def run(self):
        for i in range(10):
            print(i, True, None, 1.5, 0xFF)
        while not self.done and i in p:
            break
        try:
            raise ValueError('bad\n')
        except Exception as e:
            pass
        lambda x: x + 1
