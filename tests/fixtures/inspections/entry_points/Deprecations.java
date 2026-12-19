package tester;
@Deprecated
class Old {
    private void localOld(int count) {}
    public void classMember(int value) {}
}
class Ancient {
    @Deprecated private void privateObsolete(int value) {}
}
class Former {
    /** @deprecated gone */
    public void prior() {}
}
class DeprecatedField {
    @Deprecated public int field;
}
