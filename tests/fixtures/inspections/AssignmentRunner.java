package nulls;

/** Exercise the same definitions through normal and exceptional Java 8 paths. */
public final class AssignmentRunner {
    private AssignmentRunner() {}

    private static void expect(String name, int expected, int actual) {
        if (expected != actual) {
            throw new AssertionError(name + " expected " + expected + ", got " + actual);
        }
    }

    public static void main(String[] args) {
        String[] empty = {};
        String[] values = {"A", "BB"};
        expect("fallthrough", 0, ConditionalWrite.run(empty));
        expect("taken", 1, ConditionalWrite.run(values));
        expect("alternative", 2, CompleteWrite.run(empty));
        expect("overwritten", 2, BranchDead.run(values));
        expect("early exit", 0, WriteOrExit.run(empty));
        expect("catch", 0, TryCatchRead.run(null));
        expect("try", 2, TryCatchRead.run(values));
        expect("finally", 3, TryFinallyWrite.run(values));
        expect("copy", 2, AliasInputChanged.run(values));
        expect("capture", 2, CaptureRead.run(values));
        expect("loop", 3, ForRead.run(values));
        expect("post-increment", 2, PostReturn.run(values));
        expect("pre-increment", 3, PreReturn.run(values));
        expect("parameter", 1, ReassignParameter.run(values));
        expect("assignment", 2, AssignmentUsed.run(values));
        expect("inner", 2, InLambda.run(values));
    }
}
