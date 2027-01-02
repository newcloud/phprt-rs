-- 示例：请求头 X-Api-Version 存在且小于 2 时返回拒绝原因，触发 SecRuleScript 的规则动作。
function main()
    local v = m.getvar("REQUEST_HEADERS.X-Api-Version")
    if v ~= nil and tonumber(v) and tonumber(v) < 2 then
        return "API version too old."
    end
    return nil
end
