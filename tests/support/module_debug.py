"""Checks shared by the strict Gradle and IDEA module launch tests."""


async def debug_counter(client, main, source, stop):
    async def tool(name, **args):
        reply = await client.call_tool(name, args)
        assert not reply.isError, (name, reply.content[0].text[:500])
        return reply.structuredContent

    points = await tool("get_run_configurations", filePath=main)
    start = points["runPoints"][0]["line"]
    await tool("xdebug_set_breakpoints", breakpoints=[dict(
        filePath=main, line=stop, temporary=True, enabled=True, isLogMessage=False,
        isLogStack=False, isCaptureThreadDump=False, suspendPolicy="ALL", condition="counter == 8")])
    session = await tool("xdebug_start_debugger_session", filePath=main, line=start,
                         timeout=160000, graceWaitMs=15000)
    assert session["state"] == "paused", session["state"]
    stack = await tool("xdebug_get_stack")
    frame = stack["frames"][0]
    assert frame["line"] == stop and frame["file"] == source.as_uri(), frame
    change = await tool("xdebug_set_variable", path=["counter"], newValue="9")
    assert change["oldValue"] == "8" and change["newValue"] == "9", change
    continued = await tool("xdebug_control_session", action="RESUME")
    assert continued["status"] == "stopped", continued
    output = await tool("xdebug_get_process_output", sessionId=session["sessionId"])
    return output
