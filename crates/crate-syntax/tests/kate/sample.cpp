#include <vector>
#define MAX 10
// A comment with TODO inside
namespace app {
class Foo : public Bar {
public:
    explicit Foo(int x) : m_x(x) {}
    virtual ~Foo() = default;
    std::vector<int> items() const { return m_items; }
private:
    int m_x = 0x1F;
    double d = 1.5e3;
    const char *name = "text\n";
    char c = 'a';
};
template <typename T> T add(T a, T b) {
    if (a > b && true) { return a + b; } else { throw 1; }
    for (int i = 0; i < 10; ++i) { printf("%d", i); }
    return nullptr;
}
}
