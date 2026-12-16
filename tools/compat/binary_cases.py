"""Differential checks against a compiled Java 8 library without source attachments."""
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile

IMPORTS = """import fixture.Store;
import fixture.Store.*;
import static fixture.Store.read;
import static fixture.Store.group;
"""

LIBRARY = """package fixture;

public class Store implements AutoCloseable {
    public static class Failure extends Exception {}
    public static class Limit extends Failure {}
    public static class Crash extends RuntimeException {}
    public static class Sender { public void send() throws Failure {} }
    public static class Channel extends Sender {}
    public static class Session<E extends Exception> {
        public void run() throws E {}
        public <E extends Exception> void check(E error) throws E { throw error; }
    }
    public static class Stream extends Session<java.io.IOException> {}
    public interface Task<E extends Exception> { void run() throws E; }
    public interface Reader { String read(int item) throws Failure; }
    public interface Close { void stop() throws java.io.IOException; }
    public Store() {}
    public Store(String path) throws Failure {}
    public static String read(int n) throws Failure { return ""; }
    public static String read(String id) { return ""; }
    public static void group(String name, int... ids) throws Failure {}
    public static void readAll() throws Failure, java.io.IOException {}
    public static Channel channel(){return new Channel();}
    public static Store open() throws Limit {return new Store();}
    public static <E extends Exception> void raise(E error) throws E {throw error;}
    public void fail() throws Limit {}
    public void crash() throws Crash {}
    public void close() throws java.io.IOException {}
    public int count() {return 5;}
    public String label() {return "";}
}
"""


def attach(root):
    dest = root / "lib/store.jar"
    dest.parent.mkdir(exist_ok=True)
    compiler = Path(os.environ["JAVA_HOME"], "bin", "javac")
    with TemporaryDirectory() as tmp:
        src = Path(tmp, "Store.java")
        src.write_text(LIBRARY, encoding="utf-8")
        version = subprocess.check_output([compiler, "-version"], stderr=subprocess.STDOUT, text=True)
        flags = ["-source", "8", "-target", "8"] if "1.8." in version else ["--release", "8"]
        subprocess.run([compiler, *flags, "-proc:none", "-d", tmp, src], check=True, timeout=60)
        with ZipFile(dest, "x") as jar:
            for file in sorted(Path(tmp, "fixture").glob("*.class")):
                assert file.read_bytes()[6:8] == b"\0\x34"
                jar.write(file, file.relative_to(tmp))
    iml = root / "sample.iml"
    entry = """  <orderEntry type="module-library">
   <library name="store"><CLASSES>
    <root url="jar://$MODULE_DIR$/lib/store.jar!/"/>
   </CLASSES></library>
  </orderEntry>
"""
    iml.write_text(iml.read_text().replace(" </component>", entry + " </component>"))
    return dest


ERRORS = {
    "NewLibrary": 'void run(){new Store("user");}',
    "StaticImported": 'String run(){return read(3);}',
    "StaticQualified": 'String run(){return fixture.Store.read(3);}',
    "StaticType": 'String run(){return Store.read(3);}',
    "VariableArity": 'void run(){group("empty");}',
    "VariableArray": 'void run(){group("array", new int[]{1,2});}',
    "VariableTail": 'void run(){group("tail",1,2,3);}',
    "TwoExceptions": 'void run(){Store.readAll();}',
    "OneDeclared": 'void run() throws Failure {Store.readAll();}',
    "ReceiveException": 'void run(Store s){s.fail();}',
    "Chain": 'void run(){Store.channel().send();}',
    "CatchNarrow": 'void run(){try{Store.read(3);}catch(Limit e){}}',
    "CatchEmpty": 'void run(){try{Store.read("key");}catch(Failure e){}}',
    "CatchParentFirst": 'void run(Store s){try{s.fail();}catch(Failure e){}catch(Limit e){}}',
    "ResourceClose": 'void run(){try(Store s=new Store()) {}}',
    "ResourceOpen": 'void run() throws java.io.IOException {try(Store s=Store.open()) {}}',
    "CallGeneric": 'void run(){Store.raise(new java.io.IOException());}',
    "ClassGeneric": 'void run(Session<java.sql.SQLException> s){s.run();}',
    "ShadowGeneric": 'void run(Session<Failure> s){s.check(new java.io.IOException());}',
    "InheritedGeneric": 'void run(Stream s){s.run();}',
    "GenericLambda": 'Task<Limit> run(){return () -> Store.read(1);}',
    "RunnableLambda": 'Runnable run(){return () -> Store.read(1);}',
    "MethodRef": 'Runnable run(Store s){return s::fail;}',
    "StaticRef": 'java.util.function.IntFunction<String> run(){return Store::read;}',
    "OverrideBad": 'static class C extends Sender { public void send() throws java.io.IOException {} }',
    "AssignPrimitive": 'String run(Store s){return s.count();}',
    "AssignString": 'int run(Store s){return s.label();}',
    "BoundMethod": 'void run(Close c){c.stop();}',
    "CustomThrow": 'void run(){throw new Failure();}',
    "UncheckedOpen": 'void run(){Store.open();}',
}

CLEAN = {
    "StringOverload": 'String run(){return read("id");}',
    "DefaultNew": 'void run(){new Store();}',
    "CatchSuper": 'void run(Store s){try{s.fail();}catch(Failure e){}}',
    "CatchSame": 'void run(){try{Store.read(1);}catch(Failure e){}}',
    "DeclaresBoth": 'void run() throws Exception {Store.readAll();}',
    "CatchesBoth": 'void run(){try{Store.readAll();}catch(Failure|java.io.IOException e){}}',
    "UncheckedThrow": 'void run(){throw new Crash();}',
    "UncheckedCall": 'void run(Store s){s.crash();}',
    "UncheckedGeneric": 'void run(){Store.raise(new IllegalStateException());}',
    "ClassRuntime": 'void run(Session<RuntimeException> s){s.run();}',
    "ClassSafe": 'void run(Session<Failure> s) throws Failure {s.run();}',
    "GenericOverride": 'void run(Session<Failure> s) throws java.io.IOException {s.check(new java.io.IOException());}',
    "CloseSafe": 'void run() throws java.io.IOException {try(Store s = new Store()){}}',
    "ChainSafe": 'void run() throws Failure {Store.channel().send();}',
    "DeclaredStream": 'void run(Stream s) throws java.io.IOException {s.run();}',
    "LambdaCovered": 'Task<Failure> run(){return () -> Store.read(1);}',
    "RefCovered": 'Task<Failure> run(Store s){return s::fail;}',
    "StaticCovered": 'Reader run(){return Store::read;}',
    "CloseCovered": 'Close run(Store s){return s::close;}',
    "OverrideAllowed": 'static class C extends Sender { public void send() throws Limit {} }',
    "IntResult": 'long run(Store s){return s.count();}',
    "StringResult": 'Object run(Store s){return s.label();}',
    "GenericType": 'void run(Session<Crash> s){s.run();}',
    "CloseDeclared": 'void run(Close c) throws java.io.IOException {c.stop();}',
}
