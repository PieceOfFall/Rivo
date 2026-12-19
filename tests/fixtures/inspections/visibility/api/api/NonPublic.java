package api;
class NonPublic {
    public Hidden packageValue;
    private static class Secret {}
    public Secret secret;
    public class Nested {
        public Hidden fromPublic;
        public Secret fromPrivate;
    }
}
