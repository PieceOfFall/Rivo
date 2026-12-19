package check;
interface Earlier {
    /** Original. */
    Number read();
}
interface Later extends Earlier {
    /** Later. */
    Number read();
}
interface Specific extends Earlier {
    /** Specific. */
    Integer read();
}
interface Peer {
    /** Peer. */
    Number read();
}
interface Supplied extends Earlier {
    default Number read() { return 0; } // probe
}
abstract class Begin implements Earlier {}
abstract class Joining extends Begin implements Later {}
abstract class Narrowing extends Begin implements Specific {}
abstract class FirstTwo implements Earlier, Later {}
abstract class Swap implements Later, Earlier {}
abstract class Narrow implements Specific, Earlier {}
abstract class TripleRoot implements Earlier, Later, Peer {}
abstract class TripleMiddle implements Peer, Earlier, Later {}
abstract class TripleEnd implements Later, Earlier, Peer {}
abstract class Defaults extends Begin implements Supplied {}
class CheckJoining extends Joining {
    public Integer read() { return 2; } // probe
}
class CheckNarrowing extends Narrowing {
    public Integer read() { return 2; } // probe
}
class CheckFirstTwo extends FirstTwo {
    public Integer read() { return 2; } // probe
}
class CheckSwap extends Swap {
    public Integer read() { return 2; } // probe
}
class CheckNarrow extends Narrow {
    public Integer read() { return 2; } // probe
}
class CheckTripleRoot extends TripleRoot {
    public Integer read() { return 2; } // probe
}
class CheckTripleMiddle extends TripleMiddle {
    public Integer read() { return 2; } // probe
}
class CheckTripleEnd extends TripleEnd {
    public Integer read() { return 2; } // probe
}
class CheckDefaults extends Defaults {
    public Integer read() { return 2; } // probe
}
