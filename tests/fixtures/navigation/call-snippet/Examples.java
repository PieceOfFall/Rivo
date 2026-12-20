package eg;
class Base {
    public int score() {return 1;}
    public int score(int n) {return n;}
    public Base make() {return this;}
}
class Derived extends Base { @Override public int score() {return 2;} }
class Unrelated { public int score() {return 0;} }
/**
 * {@snippet :
 * Base instance = new Base();
 * int saved = instance.score();
 * instance.score();
 * instance.score(42);
 * instance.make().score();
 * int combined = instance.score() + instance.score();
 * }
 *
 * {@snippet lang="java" :
 * Base receiver = new Base();
 * if (receiver != null) receiver.score();
 * Runnable r = () -> receiver.score();
 * new Unrelated().score();
 * }
 *
 * {@snippet lang="text" :
 * new Base().score();
 * }
 *
 * {@code new Base().score();}
 * @see Base#score()
 */
class Examples {
    int actual(Base base) {return base.score();}
}
